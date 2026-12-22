// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.hub_to_series` (docs/specs/catalog/series.md, §3).

use std::collections::BTreeSet;

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::hub_series::{HubToSeries, SeriesHub, SeriesWork, series_relation};
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef, Statement};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{record_changed, refused};
use crate::instance_move::forget;
use crate::statements::{read_statements, replace_property};
use crate::{CommandFailed, StoreError, WriteTx};

/// Takes every Work out of the Hub, gives each one the relation to the series, and deletes
/// the Hub (items 7 to 9). All or nothing: the writer's transaction rolls back a refusal.
pub(crate) fn hub_to_series(
    tx: &WriteTx<'_>,
    change: &HubToSeries,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let current: Option<i64> = connection
        .query_row(
            "SELECT row_version FROM hubs WHERE id = ?1",
            params![change.hub.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some(current) = current else {
        return Err(refused(CatalogRefusal::UnknownHub(change.hub)));
    };
    if current != change.version {
        return Err(refused(CatalogRefusal::Stale {
            read: change.version,
            current,
        }));
    }
    let stored = hub_works(connection, change.hub.0).map_err(StoreError::from)?;
    let sent: BTreeSet<i64> = change.volumes.iter().map(|volume| volume.work.0).collect();
    if stored != sent || sent.len() != change.volumes.len() {
        return Err(refused(CatalogRefusal::HubWorksChanged(change.hub)));
    }
    let mut works = Vec::with_capacity(change.volumes.len());
    for volume in &change.volumes {
        let current: i64 = connection
            .query_row(
                "SELECT row_version FROM works WHERE id = ?1",
                params![volume.work.0],
                |row| row.get(0),
            )
            .map_err(StoreError::from)?;
        if current != volume.version {
            return Err(refused(CatalogRefusal::Stale {
                read: volume.version,
                current,
            }));
        }
        join_series(
            tx,
            volume.work,
            &series_relation(&change.title, volume.enumeration.as_deref()),
        )?;
        works.push(volume.work);
    }
    // Its Works left it on purpose: only its number stays (record-bin.md, item 8).
    crate::record_bin::keep_hub_number(tx, change.hub)?;
    forget(
        connection,
        EntityKind::Hub,
        change.hub.0,
        &format!("h{}", change.hub.0),
    )?;
    connection
        .execute("DELETE FROM hubs WHERE id = ?1", params![change.hub.0])
        .map_err(StoreError::from)?;
    Ok(CatalogOutput::HubTurnedSeries {
        hub: change.hub,
        works,
    })
}

/// The ids of the Hub's Works.
fn hub_works(connection: &Connection, hub: i64) -> Result<BTreeSet<i64>, rusqlite::Error> {
    let mut query = connection.prepare_cached("SELECT id FROM works WHERE hub_id = ?1")?;
    query.query_map(params![hub], |row| row.get(0))?.collect()
}

/// Takes the Work out of its Hub, appends the series relation to its relations, raises
/// its version and re-indexes its Instances.
fn join_series(
    tx: &WriteTx<'_>,
    work: WorkId,
    relation: &Statement,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let subject = EntityRef {
        entity: EntityKind::Work,
        id: work.0,
    };
    let mut relations: Vec<Statement> = read_statements(connection, subject)?
        .into_iter()
        .filter(|statement| statement.property == "relation")
        .collect();
    relations.push(relation.clone());
    replace_property(connection, subject, "relation", &relations)?;
    connection
        .execute(
            "UPDATE works SET hub_id = NULL, row_version = row_version + 1 WHERE id = ?1",
            params![work.0],
        )
        .map_err(StoreError::from)?;
    let instances: Vec<i64> = {
        let mut query = connection
            .prepare_cached("SELECT id FROM instances WHERE work_id = ?1 ORDER BY id")
            .map_err(StoreError::from)?;
        query
            .query_map(params![work.0], |row| row.get(0))
            .map_err(StoreError::from)?
            .collect::<Result<_, _>>()
            .map_err(StoreError::from)?
    };
    for instance in instances {
        record_changed(tx, InstanceId(instance))?;
    }
    Ok(())
}

/// The Hub and its Works as the series dialog shows them (item 5), Works in the order the
/// family lists them (by id).
pub(crate) fn series_hub(
    connection: &Connection,
    hub: HubId,
) -> Result<Option<SeriesHub>, rusqlite::Error> {
    let head: Option<(i64, String)> = connection
        .query_row(
            "SELECT row_version, title FROM hubs WHERE id = ?1",
            params![hub.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((version, title)) = head else {
        return Ok(None);
    };
    let mut query = connection
        .prepare_cached("SELECT id, row_version, title FROM works WHERE hub_id = ?1 ORDER BY id")?;
    let works = query
        .query_map(params![hub.0], |row| {
            Ok(SeriesWork {
                work: WorkId(row.get(0)?),
                version: row.get(1)?,
                title: row.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(Some(SeriesHub {
        hub,
        version,
        title,
        works,
    }))
}
