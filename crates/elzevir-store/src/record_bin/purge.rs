// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.purge_deletion`: what a deletion still has in the bin goes for good, and its
//! line stays (docs/specs/catalog/record-bin.md, items 42 and 43). Koha:
//! `cleanup_database.pl --deleted-catalog`.

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::record_bin::{Needed, PurgeDeletion, PurgeRefusal, Purged};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::EntityKind;
use rusqlite::{Connection, params};

use super::restore::in_bin;
use super::{entity, table};
use crate::catalog::refused;
use crate::{CommandFailed, StoreError, WriteTx};

/// What each kind of block needs of the one it was under: the blocks of deletion `?1` that
/// something of another one could not come back without. The Hub of a Work is only in its
/// image.
const NEEDED: [(EntityKind, EntityKind, &str); 3] = [
    (
        EntityKind::Hub,
        EntityKind::Work,
        "SELECT p.id, c.id, c.title, c.audit_seq, c.image IS NOT NULL
         FROM deleted_hubs p
         JOIN deleted_works c ON json_extract(c.image, '$.entity.work.hub') = p.id
         WHERE p.audit_seq = ?1 AND p.image IS NOT NULL AND p.purged_at IS NULL
           AND c.purged_at IS NULL AND c.audit_seq IS NOT ?1
         ORDER BY p.id, c.id",
    ),
    (
        EntityKind::Work,
        EntityKind::Instance,
        "SELECT p.id, c.id, c.title, c.audit_seq, c.image IS NOT NULL
         FROM deleted_works p JOIN deleted_instances c ON c.work_id = p.id
         WHERE p.audit_seq = ?1 AND p.image IS NOT NULL AND p.purged_at IS NULL
           AND c.purged_at IS NULL AND c.audit_seq IS NOT ?1
         ORDER BY p.id, c.id",
    ),
    (
        EntityKind::Instance,
        EntityKind::Item,
        "SELECT p.id, c.id, coalesce(c.barcode, c.inventory_number, CAST(c.id AS TEXT)),
                c.audit_seq, c.image IS NOT NULL
         FROM deleted_instances p JOIN deleted_items c ON c.instance_id = p.id
         WHERE p.audit_seq = ?1 AND p.image IS NOT NULL AND p.purged_at IS NULL
           AND c.purged_at IS NULL AND c.audit_seq IS NOT ?1
           -- An Item of a merged record comes back to the one that stayed.
           AND NOT EXISTS (SELECT 1 FROM record_merges m
                           WHERE m.entity_kind = 3 AND m.absorbed_id = p.id AND m.active = 1)
         ORDER BY p.id, c.id",
    ),
];

/// What other deletions need of `deletion` (item 43), read the same way by the page and by
/// the writer.
pub(super) fn needed(connection: &Connection, deletion: i64) -> rusqlite::Result<Vec<Needed>> {
    let mut found = Vec::new();
    for (above, below, sql) in NEEDED {
        let mut statement = connection.prepare_cached(sql)?;
        let mut rows = statement.query(params![deletion])?;
        while let Some(row) = rows.next()? {
            let kept: bool = row.get(4)?;
            found.push(Needed {
                block: entity(above, row.get(0)?),
                by: entity(below, row.get(1)?),
                known_as: row.get(2)?,
                deletion: row.get::<_, Option<i64>>(3)?.filter(|_| kept),
            });
        }
    }
    Ok(found)
}

/// `catalog.purge_deletion`.
pub(crate) fn purge_deletion(
    tx: &WriteTx<'_>,
    command: PurgeDeletion,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let deletion = command.deletion;
    let blocks = in_bin(connection, deletion)?;
    if blocks.is_empty() {
        return Err(refused(CatalogRefusal::Purge(PurgeRefusal::DeletionGone(
            deletion,
        ))));
    }
    let needed = needed(connection, deletion).map_err(StoreError::from)?;
    if !needed.is_empty() {
        return Err(refused(CatalogRefusal::Purge(PurgeRefusal::Needed(needed))));
    }
    let records = records(connection, deletion).map_err(StoreError::from)?;
    empty(connection, deletion).map_err(StoreError::from)?;
    Ok(CatalogOutput::Purged(Purged { blocks, records }))
}

/// The records in the catalog that the Items of `deletion` were of.
fn records(connection: &Connection, deletion: i64) -> rusqlite::Result<Vec<InstanceId>> {
    connection
        .prepare_cached(
            "SELECT DISTINCT i.id FROM deleted_items d JOIN instances i ON i.id = d.instance_id
             WHERE d.audit_seq = ?1 AND d.image IS NOT NULL AND d.purged_at IS NULL
             ORDER BY i.id",
        )?
        .query_map(params![deletion], |row| Ok(InstanceId(row.get(0)?)))?
        .collect()
}

/// Takes from the lines of `deletion` what could bring their blocks back, and dates it. What
/// the histories and the reports read of them stays (item 42).
fn empty(connection: &Connection, deletion: i64) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM deleted_instance_files
         WHERE instance_id IN (SELECT id FROM deleted_instances
                               WHERE audit_seq = ?1 AND image IS NOT NULL)",
        params![deletion],
    )?;
    crate::call_batches::forget(connection, deletion)?;
    crate::kept_numbers::forget(connection, deletion)?;
    crate::kit_pieces::forget_deleted(connection, deletion)?;
    crate::spine_labels::forget(connection, deletion)?;
    for (kind, also) in [
        (EntityKind::Hub, ""),
        (EntityKind::Work, ""),
        (EntityKind::Instance, ", marcxml = ''"),
        (EntityKind::Item, ", statements = '[]'"),
    ] {
        crate::record_batches::forget(connection, kind, table(kind), deletion)?;
        crate::import_register::forget(connection, kind, table(kind), deletion)?;
        connection.execute(
            &format!(
                "UPDATE {} SET image = NULL,
                        purged_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'){also}
                 WHERE audit_seq = ?1 AND image IS NOT NULL AND purged_at IS NULL",
                table(kind)
            ),
            params![deletion],
        )?;
    }
    crate::record_merge::forget_manifest(connection, deletion)
}
