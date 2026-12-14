// SPDX-License-Identifier: GPL-3.0-or-later
//! Vendors for the acquisitions' search index (docs/specs/acquisitions/vendors.md,
//! item 24): the reindex effects of each command and the documents the indexer reads.

use elzevir_app::acquisition_search::{REINDEX_VENDOR, VendorDocument, VendorDocuments};
use elzevir_app::search::SearchError;
use elzevir_app::vendors::VendorId;
use rusqlite::{Connection, OptionalExtension};

use crate::cached::CachedStatements;
use crate::writer::WriteTx;
use crate::{CommandHandler, Store, StoreError};

/// Turns the vendors the triggers of `vendor_index.sql` noted during this command into
/// reindex effects of the command, and forgets them.
///
/// # Errors
///
/// Fails if the effects cannot be written.
pub(crate) fn announce(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    let connection = tx.connection();
    connection.execute_cached(
        "INSERT INTO effect_outbox (audit_seq, kind, payload)
         SELECT ?1, ?2, json_object('vendor', vendor_id)
         FROM vendor_changes ORDER BY vendor_id",
        rusqlite::params![tx.audit_seq(), REINDEX_VENDOR],
    )?;
    connection.execute_cached("DELETE FROM vendor_changes", [])?;
    Ok(())
}

/// The document of one vendor, `None` once it is gone.
fn document(connection: &Connection, id: VendorId) -> rusqlite::Result<Option<VendorDocument>> {
    let Some((name, active)) = connection
        .prepare_cached("SELECT name, active FROM vendors WHERE id = ?1")?
        .query_row([id.0], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?
    else {
        return Ok(None);
    };
    let other_names = connection
        .prepare_cached("SELECT name FROM vendor_other_names WHERE vendor_id = ?1 ORDER BY place")?
        .query_map([id.0], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(Some(VendorDocument {
        id,
        name,
        other_names,
        active,
    }))
}

impl<H: CommandHandler> VendorDocuments for Store<H>
where
    Store<H>: Send + Sync,
{
    fn vendor_documents(
        &self,
        ids: &[VendorId],
    ) -> Result<Vec<(VendorId, Option<VendorDocument>)>, SearchError> {
        self.readers()
            .read(|c| {
                ids.iter()
                    .map(|id| Ok((*id, document(c, *id)?)))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|error| SearchError(error.to_string()))
    }
}
