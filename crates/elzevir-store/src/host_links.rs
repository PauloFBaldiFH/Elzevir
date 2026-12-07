// SPDX-License-Identifier: GPL-3.0-or-later
//! The index of parts and hosts (docs/specs/catalog/parts-and-host.md, items 5, 7, 8 and
//! 11). A host entry lives in the part's statements; this module keeps three tables that
//! only index them: each Instance's own control number, the control numbers each entry
//! names, and the host of this catalog each entry resolves to. The writer rebuilds them
//! whenever an Instance's statements are written, so they never disagree with the
//! description.

use std::collections::BTreeSet;

use elzevir_app::hosts::{ControlNumber, host_keys, own_control_number, resolve};
use elzevir_domain::statement::{EntityKind, EntityRef, Statement};
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;
use crate::schema::HOSTS_VERSION;
use crate::statements::read_statements;

/// Rebuilds the index of `instance` from its statements as just written, then relinks the
/// parts its control number names or named. A part whose host changes gets a new version
/// (item 11). Migrations older than the index's own leave it alone: the index's migration
/// builds it whole.
pub(crate) fn refresh(
    connection: &Connection,
    instance: i64,
    statements: &[Statement],
) -> Result<(), StoreError> {
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version < HOSTS_VERSION {
        return Ok(());
    }
    let before = stored_number(connection, instance)?;
    let own = own_control_number(statements);
    index(connection, instance, own.as_ref(), statements)?;
    relink(connection, instance)?;
    if before == own {
        return Ok(());
    }
    let mut parts = linked_parts(connection, instance)?;
    for number in [&before, &own].into_iter().flatten() {
        parts.extend(parts_naming(connection, &number.number)?);
    }
    parts.remove(&instance);
    for part in parts {
        if relink(connection, part)? {
            connection.execute(
                "UPDATE instances SET row_version = row_version + 1 WHERE id = ?1",
                params![part],
            )?;
        }
    }
    Ok(())
}

/// Builds the whole index from the stored statements (migration 142).
pub(crate) fn backfill(connection: &Connection) -> Result<(), StoreError> {
    let instances: Vec<i64> = connection
        .prepare("SELECT id FROM instances ORDER BY id")?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for &instance in &instances {
        let statements = read_statements(
            connection,
            EntityRef {
                entity: EntityKind::Instance,
                id: instance,
            },
        )?;
        let own = own_control_number(&statements);
        index(connection, instance, own.as_ref(), &statements)?;
    }
    let parts: Vec<i64> = connection
        .prepare("SELECT DISTINCT part_id FROM host_keys ORDER BY part_id")?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for part in parts {
        relink(connection, part)?;
    }
    Ok(())
}

/// Replaces the control number and the entries' keys of `instance`.
fn index(
    connection: &Connection,
    instance: i64,
    own: Option<&ControlNumber>,
    statements: &[Statement],
) -> Result<(), StoreError> {
    connection.execute(
        "DELETE FROM control_numbers WHERE instance_id = ?1",
        params![instance],
    )?;
    if let Some(own) = own {
        connection.execute(
            "INSERT INTO control_numbers (instance_id, number, agency) VALUES (?1, ?2, ?3)",
            params![
                instance,
                own.number,
                own.agency.as_deref().unwrap_or_default()
            ],
        )?;
    }
    connection.execute(
        "DELETE FROM host_keys WHERE part_id = ?1",
        params![instance],
    )?;
    let mut insert = connection.prepare_cached(
        "INSERT INTO host_keys (part_id, entry, rank, number, agency) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for (entry, keys) in (0_i64..).zip(host_keys(statements)) {
        for (rank, key) in (0_i64..).zip(keys) {
            insert.execute(params![
                instance,
                entry,
                rank,
                key.number,
                key.agency.unwrap_or_default()
            ])?;
        }
    }
    Ok(())
}

/// Resolves every entry of `part` again (item 8). An entry stays unlinked when its keys
/// name no single record, name the part itself, name a host already linked by an earlier
/// entry, or name a host whose own hosts lead back to the part (item 4). Returns whether
/// any link changed.
fn relink(connection: &Connection, part: i64) -> Result<bool, StoreError> {
    let before = links(connection, part)?;
    connection.execute(
        "DELETE FROM instance_hosts WHERE part_id = ?1",
        params![part],
    )?;
    let mut keys: Vec<(i64, Vec<ControlNumber>)> = Vec::new();
    {
        let mut rows = connection.prepare_cached(
            "SELECT entry, number, agency FROM host_keys WHERE part_id = ?1 ORDER BY entry, rank",
        )?;
        let mut rows = rows.query(params![part])?;
        while let Some(row) = rows.next()? {
            let entry: i64 = row.get(0)?;
            let agency: String = row.get(2)?;
            let key = ControlNumber {
                number: row.get(1)?,
                agency: Some(agency).filter(|a| !a.is_empty()),
            };
            match keys.last_mut() {
                Some((current, entry_keys)) if *current == entry => entry_keys.push(key),
                _ => keys.push((entry, vec![key])),
            }
        }
    }
    let mut chosen = BTreeSet::new();
    for (entry, keys) in keys {
        let host = resolve(&keys, |number, agency| find(connection, number, agency))?;
        let Some(host) = host else { continue };
        if host == part || chosen.contains(&host) || reaches(connection, host, part)? {
            continue;
        }
        chosen.insert(host);
        connection.execute(
            "INSERT INTO instance_hosts (part_id, entry, host_id) VALUES (?1, ?2, ?3)",
            params![part, entry, host],
        )?;
    }
    Ok(links(connection, part)? != before)
}

/// At most two Instances with `number` and, when given, `agency`.
fn find(
    connection: &Connection,
    number: &str,
    agency: Option<&str>,
) -> Result<Vec<i64>, StoreError> {
    let found = match agency {
        Some(agency) => connection
            .prepare_cached(
                "SELECT instance_id FROM control_numbers WHERE number = ?1 AND agency = ?2 LIMIT 2",
            )?
            .query_map(params![number, agency], |row| row.get(0))?
            .collect::<Result<_, _>>()?,
        None => connection
            .prepare_cached("SELECT instance_id FROM control_numbers WHERE number = ?1 LIMIT 2")?
            .query_map(params![number], |row| row.get(0))?
            .collect::<Result<_, _>>()?,
    };
    Ok(found)
}

/// Whether `part` is among `host` and the hosts above it.
fn reaches(connection: &Connection, host: i64, part: i64) -> Result<bool, StoreError> {
    Ok(connection
        .prepare_cached(
            "WITH RECURSIVE up(id) AS (
                 SELECT ?1
                 UNION
                 SELECT h.host_id FROM instance_hosts h JOIN up ON h.part_id = up.id
             )
             SELECT 1 FROM up WHERE id = ?2 LIMIT 1",
        )?
        .query_row(params![host, part], |_| Ok(()))
        .optional()?
        .is_some())
}

fn links(connection: &Connection, part: i64) -> Result<Vec<(i64, i64)>, StoreError> {
    Ok(connection
        .prepare_cached(
            "SELECT entry, host_id FROM instance_hosts WHERE part_id = ?1 ORDER BY entry",
        )?
        .query_map(params![part], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?)
}

fn stored_number(
    connection: &Connection,
    instance: i64,
) -> Result<Option<ControlNumber>, StoreError> {
    Ok(connection
        .prepare_cached("SELECT number, agency FROM control_numbers WHERE instance_id = ?1")?
        .query_row(params![instance], |row| {
            let agency: String = row.get(1)?;
            Ok(ControlNumber {
                number: row.get(0)?,
                agency: Some(agency).filter(|a| !a.is_empty()),
            })
        })
        .optional()?)
}

fn linked_parts(connection: &Connection, host: i64) -> Result<BTreeSet<i64>, StoreError> {
    Ok(connection
        .prepare_cached("SELECT part_id FROM instance_hosts WHERE host_id = ?1")?
        .query_map(params![host], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}

fn parts_naming(connection: &Connection, number: &str) -> Result<BTreeSet<i64>, StoreError> {
    Ok(connection
        .prepare_cached("SELECT part_id FROM host_keys WHERE number = ?1")?
        .query_map(params![number], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}
