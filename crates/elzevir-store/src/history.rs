// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of an entity, read from `audit_log` through `audit_entities`
//! (docs/specs/catalog/history.md).

use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unmerge::{KeptAuthorityMerge, UndoAuthorityMerge};
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::history::{HistoryReader, ImportOrigin, LoggedCommand, pairs};
use elzevir_app::undo::{KeptSave, Saved};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, params};

use crate::ElzevirStore;
use crate::statements::kind_number;

impl HistoryReader for ElzevirStore {
    fn history(
        &self,
        entity: EntityRef,
        limit: usize,
    ) -> Result<Vec<LoggedCommand>, CatalogReadError> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.readers()
            .read(|c| {
                let mut statement = c.prepare_cached(
                    "SELECT l.at, s.login, l.command, l.kind, l.seq
                     FROM audit_entities e
                     JOIN audit_log l ON l.seq = e.audit_seq
                     LEFT JOIN staff_accounts s ON s.id = l.actor
                     WHERE e.entity_kind = ?1 AND e.entity_id = ?2
                     ORDER BY e.audit_seq DESC
                     LIMIT ?3",
                )?;
                let rows = statement
                    .query_map(
                        params![kind_number(entity.entity), entity.id, limit],
                        |row| {
                            Ok((
                                LoggedCommand {
                                    seq: row.get(4)?,
                                    at: row.get(0)?,
                                    actor: row.get(1)?,
                                    command: row.get(2)?,
                                    deleted_items: Vec::new(),
                                },
                                row.get::<_, String>(3)?,
                                row.get::<_, i64>(4)?,
                            ))
                        },
                    )?
                    .collect::<Result<Vec<_>, _>>()?;
                rows.into_iter()
                    .map(|(mut logged, kind, seq)| {
                        if kind == "catalog.delete_items" && entity.entity == EntityKind::Instance {
                            logged.deleted_items =
                                deleted_from(c, entity.id, seq, &logged.command)?;
                        }
                        if kind == "catalog.purge_deletion" && entity.entity == EntityKind::Instance
                        {
                            logged.deleted_items = purged_of(c, entity.id, seq)?;
                        }
                        Ok(logged)
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn last_save(&self, saved: &[Saved]) -> Result<Option<i64>, CatalogReadError> {
        self.readers()
            .read(|c| crate::record_bin::last_save(c, saved))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn save(&self, seq: i64) -> Result<Option<KeptSave>, CatalogReadError> {
        self.readers()
            .read(|c| crate::record_bin::kept_save(c, seq))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn merges_of(&self, block: EntityRef) -> Result<Vec<i64>, CatalogReadError> {
        self.readers()
            .read(|c| crate::record_merge::merges_of(c, block))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn authority_merge(
        &self,
        undo: UndoAuthorityMerge,
    ) -> Result<Option<KeptAuthorityMerge>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_unmerge::kept_merge(c, undo))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn authority_merges(
        &self,
        kept: LinkedAuthority,
    ) -> Result<Vec<KeptAuthorityMerge>, CatalogReadError> {
        self.readers()
            .read(|c| crate::authority_unmerge::merges_into(c, kept))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    /// Reads `import_source_rows` and their activity, never the batch, so the panel
    /// outlives the staged files (import-recipe.md, Keeping preserved cells, point 7).
    fn import_origin(
        &self,
        instance: InstanceId,
        limit: usize,
    ) -> Result<Vec<ImportOrigin>, CatalogReadError> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.readers()
            .read(|c| {
                c.prepare_cached(
                    "SELECT a.started_at, s.login, r.origin, r.external_id, r.preserved
                     FROM import_source_rows r
                     JOIN import_activities a ON a.id = r.activity_id
                     LEFT JOIN staff_accounts s ON s.id = a.staff_id
                     WHERE r.instance_id = ?1
                     ORDER BY a.started_at DESC, a.id DESC, r.origin, r.external_id
                     LIMIT ?2",
                )?
                .query_map(params![instance.0, limit], |row| {
                    Ok(ImportOrigin {
                        at: row.get(0)?,
                        staff: row.get(1)?,
                        origin: row.get(2)?,
                        identity: pairs(&row.get::<_, String>(3)?),
                        preserved: pairs(&row.get::<_, String>(4)?),
                    })
                })?
                .collect()
            })
            .map_err(|e| CatalogReadError(e.to_string()))
    }
}

/// The Items of `instance` that the logged `catalog.delete_items` numbered `seq` deleted, by
/// barcode, else accession number, else number: read back from `deleted_items`, or from the
/// catalog when they were restored since (docs/specs/catalog/item-batches.md, item 29;
/// record-bin.md, item 18).
fn deleted_from(
    connection: &Connection,
    instance: i64,
    seq: i64,
    command: &str,
) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare_cached(
            "SELECT label FROM (
                 SELECT id, coalesce(barcode, inventory_number, CAST(id AS TEXT)) AS label
                 FROM deleted_items
                 WHERE instance_id = ?1
                   AND id IN (SELECT value FROM json_each(?2, '$.Catalog.DeleteItems.items'))
                 UNION ALL
                 SELECT i.id, coalesce(i.barcode, i.inventory_number, CAST(i.id AS TEXT))
                 FROM items i
                 JOIN audit_entities e ON e.entity_kind = ?4 AND e.entity_id = i.id
                                      AND e.audit_seq = ?3
                 WHERE i.instance_id = ?1)
             ORDER BY id",
        )?
        .query_map(
            params![instance, command, seq, kind_number(EntityKind::Item)],
            |row| row.get(0),
        )?
        .collect()
}

/// The Items of `instance` that the command numbered `seq` deleted for good, as
/// [`deleted_from`] names them: they never come back (record-bin.md, item 46).
fn purged_of(connection: &Connection, instance: i64, seq: i64) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare_cached(
            "SELECT coalesce(d.barcode, d.inventory_number, CAST(d.id AS TEXT))
             FROM deleted_items d
             JOIN audit_entities e ON e.entity_kind = ?3 AND e.entity_id = d.id
                                  AND e.audit_seq = ?2
             WHERE d.instance_id = ?1 ORDER BY d.id",
        )?
        .query_map(
            params![instance, seq, kind_number(EntityKind::Item)],
            |row| row.get(0),
        )?
        .collect()
}
