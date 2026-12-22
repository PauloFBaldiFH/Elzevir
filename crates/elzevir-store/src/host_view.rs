// SPDX-License-Identifier: GPL-3.0-or-later
//! The hosts and parts the screens show (docs/specs/catalog/parts-and-host.md, items 19
//! and 20), read from the descriptions and the index of parts and hosts.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::host_view::{
    EntryText, HostEntry, HostParts, HostReader, InstanceHosts, LinkedInstance, MAX_SHOWN_PARTS,
    PartEntry, ShownHost, host_entries, part_entries,
};
use elzevir_app::listing::sort_key;
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use crate::statements::read_statements;
use crate::{ElzevirStore, StoreError};

impl HostReader for ElzevirStore {
    fn hosts_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, InstanceHosts>, CatalogReadError> {
        self.readers()
            .read(|c| {
                let mut found = BTreeMap::new();
                for &instance in instances {
                    let hosts = hosts(c, instance)?;
                    if !hosts.entries.is_empty() || hosts.parts > 0 {
                        found.insert(instance, hosts);
                    }
                }
                Ok(found)
            })
            .map_err(|error: StoreError| CatalogReadError(error.to_string()))
    }

    fn parts_of(&self, host: InstanceId) -> Result<Option<HostParts>, CatalogReadError> {
        self.readers()
            .read(|c| parts(c, host))
            .map_err(|error: StoreError| CatalogReadError(error.to_string()))
    }
}

/// The "In:" lines and the part count of `instance`.
pub(crate) fn hosts(c: &Connection, instance: InstanceId) -> Result<InstanceHosts, StoreError> {
    let own = if has_relations(c, instance)? {
        host_entries(&statements(c, instance)?)
    } else {
        Vec::new()
    };
    let links: BTreeMap<usize, i64> = pairs(
        c,
        "SELECT entry, host_id FROM instance_hosts WHERE part_id = ?1",
        instance,
    )?
    .into_iter()
    .filter_map(|(entry, host)| usize::try_from(entry).ok().map(|entry| (entry, host)))
    .collect();
    let mut entries = Vec::new();
    for (index, text) in own.into_iter().enumerate() {
        let host = match links.get(&index) {
            Some(&host) => linked(c, InstanceId(host))?.map(ShownHost::Linked),
            None => None,
        };
        let EntryText {
            relationship,
            place,
            described,
        } = text;
        entries.push(HostEntry {
            relationship,
            host: host.unwrap_or(ShownHost::Described(described)),
            place,
        });
    }
    // Hosts that name this Instance in their `774` and that no entry of its own links to
    // (item 12).
    let linked_hosts: BTreeSet<i64> = links.values().copied().collect();
    for (host, entry) in pairs(
        c,
        "SELECT host_id, entry FROM instance_parts WHERE part_id = ?1 ORDER BY host_id",
        instance,
    )? {
        if linked_hosts.contains(&host) {
            continue;
        }
        let Some(shown) = linked(c, InstanceId(host))? else {
            continue;
        };
        entries.push(HostEntry {
            relationship: None,
            host: ShownHost::Linked(shown),
            place: named_place(c, InstanceId(host), entry)?,
        });
    }
    Ok(InstanceHosts {
        entries,
        parts: part_ids(c, instance)?.len(),
    })
}

/// The parts of `host` by title, with their places (item 20).
fn parts(c: &Connection, host: InstanceId) -> Result<Option<HostParts>, StoreError> {
    let Some(shown) = linked(c, host)? else {
        return Ok(None);
    };
    let mut places: BTreeMap<i64, Option<String>> = BTreeMap::new();
    let named = pairs(
        c,
        "SELECT part_id, entry FROM instance_parts WHERE host_id = ?1",
        host,
    )?;
    let host_named = if named.is_empty() {
        Vec::new()
    } else {
        part_entries(&statements(c, host)?)
    };
    for (part, entry) in named {
        places.insert(part, place_of(&host_named, entry));
    }
    // The place a part gives in its own entry wins over the one the host's `774` gives.
    for (part, entry) in pairs(
        c,
        "SELECT part_id, entry FROM instance_hosts WHERE host_id = ?1",
        host,
    )? {
        let own = host_entries(&statements(c, InstanceId(part))?);
        places.insert(part, place_of(&own, entry));
    }
    let mut titled: Vec<(String, i64)> = Vec::with_capacity(places.len());
    let mut hidden = 0;
    for &part in places.keys() {
        let (title, opac_hidden): (String, bool) = c
            .prepare_cached(
                "SELECT title, EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = ?1)
                 FROM instances WHERE id = ?1",
            )?
            .query_row(params![part], |row| Ok((row.get(0)?, row.get(1)?)))?;
        hidden += usize::from(opac_hidden);
        titled.push((sort_key(&title), part));
    }
    titled.sort_unstable();
    let total = titled.len();
    let mut parts = Vec::new();
    for (_, part) in titled.into_iter().take(MAX_SHOWN_PARTS) {
        if let Some(linked) = linked(c, InstanceId(part))? {
            parts.push(PartEntry {
                part: linked,
                place: places.remove(&part).flatten(),
            });
        }
    }
    Ok(Some(HostParts {
        host: shown,
        total,
        hidden,
        parts,
    }))
}

/// The parts of `host` by title, as [`parts`] orders them, for the list of cords
/// (docs/specs/catalog/cord-list.md, item 2).
pub(crate) fn parts_by_title(
    c: &Connection,
    host: InstanceId,
) -> Result<Vec<InstanceId>, StoreError> {
    let mut titled: Vec<(String, i64)> = Vec::new();
    for part in part_ids(c, host)? {
        let title: String = c
            .prepare_cached("SELECT title FROM instances WHERE id = ?1")?
            .query_row(params![part], |row| row.get(0))?;
        titled.push((sort_key(&title), part));
    }
    titled.sort_unstable();
    Ok(titled
        .into_iter()
        .map(|(_, part)| InstanceId(part))
        .collect())
}

/// The place of `part` in `host`: the one its own entry gives, else the one of the host's
/// `774` (parts-and-host.md, item 20).
pub(crate) fn place_in(
    c: &Connection,
    host: InstanceId,
    part: InstanceId,
) -> Result<Option<String>, StoreError> {
    let entry = |sql: &str| {
        c.prepare_cached(sql)?
            .query_row(params![part.0, host.0], |row| row.get::<_, i64>(0))
            .optional()
    };
    if let Some(entry) =
        entry("SELECT entry FROM instance_hosts WHERE part_id = ?1 AND host_id = ?2")?
    {
        return Ok(place_of(&host_entries(&statements(c, part)?), entry));
    }
    match entry("SELECT entry FROM instance_parts WHERE part_id = ?1 AND host_id = ?2")? {
        Some(entry) => named_place(c, host, entry),
        None => Ok(None),
    }
}

/// Whether `instance` has any `bf:relation`, the statement every host entry is.
fn has_relations(c: &Connection, instance: InstanceId) -> Result<bool, StoreError> {
    Ok(c.prepare_cached(
        "SELECT 1 FROM statements
             WHERE subject_kind = 3 AND subject_id = ?1 AND parent IS NULL
               AND property = (SELECT id FROM ontology_names WHERE name = 'relation')
             LIMIT 1",
    )?
    .query_row(params![instance.0], |_| Ok(()))
    .optional()?
    .is_some())
}

fn statements(
    c: &Connection,
    instance: InstanceId,
) -> Result<Vec<elzevir_domain::statement::Statement>, StoreError> {
    read_statements(
        c,
        EntityRef {
            entity: EntityKind::Instance,
            id: instance.0,
        },
    )
}

/// The place a host's `774` number `entry` gives.
fn named_place(c: &Connection, host: InstanceId, entry: i64) -> Result<Option<String>, StoreError> {
    Ok(place_of(&part_entries(&statements(c, host)?), entry))
}

/// The place of entry number `entry` of `entries`.
fn place_of(entries: &[EntryText], entry: i64) -> Option<String> {
    usize::try_from(entry)
        .ok()
        .and_then(|entry| entries.get(entry))
        .and_then(|text| text.place.clone())
}

/// The parts of `host` by either field, each once.
fn part_ids(c: &Connection, host: InstanceId) -> Result<BTreeSet<i64>, StoreError> {
    Ok(c.prepare_cached(
        "SELECT part_id FROM instance_hosts WHERE host_id = ?1
             UNION SELECT part_id FROM instance_parts WHERE host_id = ?1",
    )?
    .query_map(params![host.0], |row| row.get(0))?
    .collect::<Result<_, _>>()?)
}

fn pairs(c: &Connection, sql: &str, id: InstanceId) -> Result<Vec<(i64, i64)>, StoreError> {
    Ok(c.prepare_cached(sql)?
        .query_map(params![id.0], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

/// `instance` with its Work and Hub; `None` when there is no such Instance.
fn linked(c: &Connection, instance: InstanceId) -> Result<Option<LinkedInstance>, StoreError> {
    Ok(c.prepare_cached(
        "SELECT i.title, w.id, w.title, h.id, h.title,
                EXISTS (SELECT 1 FROM opac_hidden_instances o WHERE o.id = i.id)
             FROM instances i
             JOIN works w ON w.id = i.work_id LEFT JOIN hubs h ON h.id = w.hub_id
             WHERE i.id = ?1",
    )?
    .query_row(params![instance.0], |row| {
        let hub: Option<i64> = row.get(3)?;
        Ok(LinkedInstance {
            instance,
            title: row.get(0)?,
            work: WorkId(row.get(1)?),
            work_title: row.get(2)?,
            hub: match hub {
                Some(hub) => Some((HubId(hub), row.get(4)?)),
                None => None,
            },
            opac_hidden: row.get(5)?,
        })
    })
    .optional()?)
}
