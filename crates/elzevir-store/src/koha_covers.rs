// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's local covers written by the switch (docs/specs/catalog/covers.md, items 14 to
//! 16). Koha's `imagenumber` stays in `koha_keys`, kind 8, never in the cover.

use std::collections::BTreeSet;

use elzevir_app::commands::WriteRefusal;
use elzevir_app::covers::{CoverSource, MAX_COVERS};
use elzevir_app::koha_migration::{KohaCover, KohaCoversBatch, KohaCoversMigrated};
use elzevir_domain::catalog::InstanceId;
use jiff::Timestamp;
use rusqlite::{Connection, params};

use crate::covers::{add, order, settle};
use crate::{CommandFailed, StoreError};

/// `koha_keys.kind` of a cover.
const COVER_KEY: i64 = 8;

/// Replaces the covers an earlier switch brought, then writes the batch after the
/// library's own covers of each Instance, in the one transaction of the command
/// (item 16).
pub(crate) fn migrate(
    connection: &Connection,
    batch: &KohaCoversBatch,
    at: Timestamp,
) -> Result<KohaCoversMigrated, CommandFailed<WriteRefusal>> {
    let mut touched = earlier_instances(connection)?;
    let mut done = KohaCoversMigrated {
        replaced: connection
            .execute(
                "DELETE FROM covers WHERE id IN
                     (SELECT local_id FROM koha_keys WHERE kind = ?1)",
                params![COVER_KEY],
            )
            .map_err(StoreError::from)?,
        ..KohaCoversMigrated::default()
    };
    connection
        .execute("DELETE FROM koha_keys WHERE kind = ?1", params![COVER_KEY])
        .map_err(StoreError::from)?;
    for covers in batch
        .covers
        .chunk_by(|a, b| a.biblionumber == b.biblionumber)
    {
        let Some(first) = covers.first() else {
            continue;
        };
        let Ok(instance) = crate::koha_circulation::instance(connection, first.biblionumber)?
        else {
            done.no_record += covers.len();
            continue;
        };
        let instance = InstanceId(instance);
        let added = write(connection, instance, covers, at, &mut done)?;
        done.instances += usize::from(added);
        touched.insert(instance);
    }
    for instance in touched {
        let order = order(connection, instance).map_err(StoreError::from)?;
        settle(connection, instance, &order).map_err(StoreError::from)?;
    }
    Ok(done)
}

/// The Instances that hold covers an earlier switch brought, to renumber once those go.
fn earlier_instances(connection: &Connection) -> Result<BTreeSet<InstanceId>, StoreError> {
    Ok(connection
        .prepare(
            "SELECT DISTINCT instance_id FROM covers WHERE id IN
                 (SELECT local_id FROM koha_keys WHERE kind = ?1)",
        )?
        .query_map(params![COVER_KEY], |row| row.get(0).map(InstanceId))?
        .collect::<rusqlite::Result<_>>()?)
}

/// Writes one record's covers after the Instance's own, up to [`MAX_COVERS`]; returns
/// whether any was written.
fn write(
    connection: &Connection,
    instance: InstanceId,
    covers: &[KohaCover],
    at: Timestamp,
    done: &mut KohaCoversMigrated,
) -> Result<bool, CommandFailed<WriteRefusal>> {
    let held = order(connection, instance).map_err(StoreError::from)?.len();
    let room = MAX_COVERS.saturating_sub(held);
    let (kept, past) = covers.split_at(room.min(covers.len()));
    done.too_many += past.len();
    for cover in kept {
        let id = add(
            connection,
            instance,
            &cover.cover,
            CoverSource::Local,
            None,
            at,
        )?;
        connection
            .execute(
                "INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
                params![COVER_KEY, cover.koha_id.to_string(), id.0],
            )
            .map_err(StoreError::from)?;
        done.added += 1;
    }
    Ok(!kept.is_empty())
}
