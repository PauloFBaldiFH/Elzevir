// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of an entity, read from `audit_log` through `audit_entities`
//! (docs/specs/catalog/history.md).

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::history::{HistoryReader, LoggedCommand};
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
                    "SELECT l.at, s.login, l.command, l.kind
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
                                    at: row.get(0)?,
                                    actor: row.get(1)?,
                                    command: row.get(2)?,
                                    deleted_items: Vec::new(),
                                },
                                row.get::<_, String>(3)?,
                            ))
                        },
                    )?
                    .collect::<Result<Vec<_>, _>>()?;
                rows.into_iter()
                    .map(|(mut logged, kind)| {
                        if kind == "catalog.delete_items" && entity.entity == EntityKind::Instance {
                            logged.deleted_items = deleted_from(c, entity.id, &logged.command)?;
                        }
                        Ok(logged)
                    })
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|e| CatalogReadError(e.to_string()))
    }
}

/// The Items of `instance` that a logged `catalog.delete_items` deleted, by barcode, else
/// accession number, else number, read back from `deleted_items`
/// (docs/specs/catalog/item-batches.md, item 29).
fn deleted_from(
    connection: &Connection,
    instance: i64,
    command: &str,
) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare_cached(
            "SELECT coalesce(barcode, inventory_number, CAST(id AS TEXT))
             FROM deleted_items
             WHERE instance_id = ?1
               AND id IN (SELECT value FROM json_each(?2, '$.Catalog.DeleteItems.items'))
             ORDER BY id",
        )?
        .query_map(params![instance, command], |row| row.get(0))?
        .collect()
}
