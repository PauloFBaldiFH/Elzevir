// SPDX-License-Identifier: GPL-3.0-or-later
//! Puts each command in the history of the entities it touched
//! (docs/specs/catalog/history.md, section 4): one `audit_entities` row per entity, in
//! the command's transaction.

use elzevir_app::audit_entities::{EntityKey, Touch, Touched};
use rusqlite::{OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::{StoreError, WriteTx};

/// Links the command being written to every entity of `touched`.
pub(crate) fn mark(tx: &WriteTx<'_>, touched: &Touched) -> Result<(), StoreError> {
    for touch in touched.entities() {
        // An Item or an account named by barcode or login that no longer resolves has
        // nothing to link to: the command's own entry keeps what it named.
        if let Some(id) = resolve(tx, touch)? {
            tx.connection().execute_cached(
                "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
                 VALUES (?1, ?2, ?3)",
                params![touch.entity.number(), id, tx.audit_seq()],
            )?;
        }
    }
    Ok(())
}

/// The id of the touched entity.
fn resolve(tx: &WriteTx<'_>, touch: &Touch) -> Result<Option<i64>, StoreError> {
    let connection = tx.connection();
    Ok(match &touch.key {
        EntityKey::Id(id) => Some(*id),
        EntityKey::Barcode(barcode) => connection
            .prepare_cached("SELECT id FROM items WHERE barcode = ?1")?
            .query_row([barcode], |row| row.get(0))
            .optional()?,
        EntityKey::Login(login) => connection
            .prepare_cached("SELECT id FROM staff_accounts WHERE login = ?1")?
            .query_row([login], |row| row.get(0))
            .optional()?,
    })
}
