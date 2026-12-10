// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.add_expression`: a new Work in the Hub of a stored one
//! (docs/specs/catalog/record-creation.md, items 23 to 28).

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal, HubLink};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::expression::NewWorkBeside;
use elzevir_app::listing::sort_key;
use elzevir_domain::catalog::{HubId, InstanceId};
use rusqlite::{OptionalExtension, params};

use crate::catalog::{HeadingSource, add_record_parts_from, record_changed, refused};
use crate::{CommandFailed, StoreError, WriteTx};

/// Adds the new Work and its first Instance in the stored Work's Hub. A stored Work with
/// no Hub gets one, titled as the stored Work, and joins it in the same transaction; its
/// version and its Instances' versions go up, since their pages now show the Hub.
pub(crate) fn add_expression(
    tx: &WriteTx<'_>,
    new: &NewWorkBeside,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let stored: Option<(String, Option<i64>)> = connection
        .query_row(
            "SELECT title, hub_id FROM works WHERE id = ?1",
            params![new.of.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some((title, hub)) = stored else {
        return Err(refused(CatalogRefusal::UnknownWork(new.of)));
    };
    let hub = match hub {
        Some(hub) => HubId(hub),
        None => join_new_hub(tx, new, &title)?,
    };
    let hub_title: String = connection
        .query_row(
            "SELECT title FROM hubs WHERE id = ?1",
            params![hub.0],
            |row| row.get(0),
        )
        .map_err(StoreError::from)?;
    let mut record = new.record.clone();
    record.hub = Some(HubLink::Stored(hub));
    let (work, instance, _) =
        add_record_parts_from(connection, &record, HeadingSource::Beside(new.of.0))?;
    crate::catalog::reindex(tx, instance)?;
    Ok(CatalogOutput::ExpressionAdded {
        hub,
        hub_title,
        work,
        instance,
    })
}

/// Adds the new Work and its first Instance with its relation to the stored Work and no
/// Hub, sharing the stored Work's authorities by heading.
pub(crate) fn add_related_work(
    tx: &WriteTx<'_>,
    new: &NewWorkBeside,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let known = connection
        .query_row(
            "SELECT 1 FROM works WHERE id = ?1",
            params![new.of.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(StoreError::from)?;
    if known.is_none() {
        return Err(refused(CatalogRefusal::UnknownWork(new.of)));
    }
    let mut record = new.record.clone();
    record.hub = None;
    let (work, instance, items) =
        add_record_parts_from(connection, &record, HeadingSource::Beside(new.of.0))?;
    crate::catalog::reindex(tx, instance)?;
    Ok(CatalogOutput::Record {
        work,
        instance,
        items,
    })
}

/// Creates a Hub titled `title` and puts the stored Work in it.
fn join_new_hub(
    tx: &WriteTx<'_>,
    new: &NewWorkBeside,
    title: &str,
) -> Result<HubId, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    connection
        .execute(
            "INSERT INTO hubs (title, sort_key) VALUES (?1, ?2)",
            params![title, sort_key(title)],
        )
        .map_err(StoreError::from)?;
    let hub = HubId(connection.last_insert_rowid());
    connection
        .execute(
            "UPDATE works SET hub_id = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![new.of.0, hub.0],
        )
        .map_err(StoreError::from)?;
    let instances: Vec<i64> = {
        let mut statement = connection
            .prepare_cached("SELECT id FROM instances WHERE work_id = ?1 ORDER BY id")
            .map_err(StoreError::from)?;
        statement
            .query_map(params![new.of.0], |row| row.get(0))
            .map_err(StoreError::from)?
            .collect::<Result<_, _>>()
            .map_err(StoreError::from)?
    };
    for instance in instances {
        record_changed(tx, InstanceId(instance))?;
    }
    Ok(hub)
}
