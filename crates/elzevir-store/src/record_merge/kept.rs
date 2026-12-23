// SPDX-License-Identifier: GPL-3.0-or-later
//! What the page that undoes a merge says of it (docs/specs/catalog/record-merge.md, section
//! 9).

use elzevir_app::record_merge::{HubManifest, KeptMerge, Manifest, WorkManifest};
use elzevir_domain::catalog::BatchId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use super::each;
use super::undo::Merge;
use crate::StoreError;
use crate::cached::CachedStatements;
use crate::record_bin::entity;
use crate::statements::{kind_number, kind_of};

/// The merge that the entry `save` of the log is, when it stands and can be undone.
pub(crate) fn kept_merge(
    connection: &Connection,
    save: i64,
) -> Result<Option<KeptMerge>, StoreError> {
    let found: Option<(i64, i64, i64, i64, String)> = connection
        .query_row_cached(
            "SELECT batch_id, entity_kind, kept_id, absorbed_id, manifest FROM record_merges
             WHERE audit_seq = ?1 AND active = 1 AND manifest IS NOT NULL",
            params![save],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let Some((batch, kind, kept, absorbed, manifest)) = found else {
        return Ok(None);
    };
    let kind = kind_of(kind)?;
    let merge = Merge {
        batch: BatchId(batch),
        deletion: save,
        kept: entity(kind, kept),
        absorbed: entity(kind, absorbed),
        manifest,
    };
    let (counts, blocks) = match kind {
        EntityKind::Hub => {
            let manifest: HubManifest = merge.manifest()?;
            let works = manifest.works.iter().map(|work| work.0);
            (manifest.moves(), each(EntityKind::Work, works))
        }
        EntityKind::Work => {
            let manifest: WorkManifest = merge.manifest()?;
            let instances = manifest.instances.iter().map(|instance| instance.0);
            (manifest.moves(), each(EntityKind::Instance, instances))
        }
        EntityKind::Instance | EntityKind::Item => {
            let manifest: Manifest = merge.manifest()?;
            let items = manifest.moved.items.iter().copied();
            (manifest.moves(), each(EntityKind::Item, items))
        }
    };
    let named = |block| Ok::<_, StoreError>((block, name(connection, block)?));
    Ok(Some(KeptMerge {
        batch: merge.batch,
        kept: named(merge.kept)?,
        absorbed: named(merge.absorbed)?,
        moves: counts,
        moved: blocks.into_iter().map(named).collect::<Result<_, _>>()?,
    }))
}

/// The name of a block, in the catalog or in the bin; empty when it has none.
fn name(connection: &Connection, block: EntityRef) -> Result<String, StoreError> {
    let sql = match block.entity {
        EntityKind::Hub => {
            "SELECT coalesce((SELECT title FROM hubs WHERE id = ?1),
                             (SELECT title FROM deleted_hubs WHERE id = ?1))"
        }
        EntityKind::Work => {
            "SELECT coalesce((SELECT title FROM works WHERE id = ?1),
                             (SELECT title FROM deleted_works WHERE id = ?1))"
        }
        EntityKind::Instance => {
            "SELECT coalesce((SELECT title FROM instances WHERE id = ?1),
                             (SELECT title FROM deleted_instances WHERE id = ?1))"
        }
        EntityKind::Item => {
            "SELECT coalesce((SELECT coalesce(barcode, inventory_number) FROM items WHERE id = ?1),
                             (SELECT coalesce(barcode, inventory_number)
                              FROM deleted_items WHERE id = ?1))"
        }
    };
    let name: Option<String> =
        connection.query_row_cached(sql, params![block.id], |row| row.get(0))?;
    Ok(name.unwrap_or_default())
}

/// The entries of the log that merged `block` with another, and that can still be undone.
pub(crate) fn merges_of(connection: &Connection, block: EntityRef) -> Result<Vec<i64>, StoreError> {
    Ok(connection
        .prepare_cached(
            "SELECT audit_seq FROM record_merges
             WHERE entity_kind = ?1 AND kept_id = ?2 AND active = 1 AND manifest IS NOT NULL
             UNION
             SELECT audit_seq FROM record_merges
             WHERE entity_kind = ?1 AND absorbed_id = ?2 AND active = 1
                   AND manifest IS NOT NULL",
        )?
        .query_map(params![kind_number(block.entity), block.id], |row| {
            row.get(0)
        })?
        .collect::<rusqlite::Result<_>>()?)
}
