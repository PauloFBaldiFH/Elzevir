// SPDX-License-Identifier: GPL-3.0-or-later
//! Reindexing the Instances whose Items changed availability, so the "available now"
//! filter follows circulation (docs/specs/catalog/advanced-search.md, item 33).

use elzevir_app::search::REINDEX_INSTANCE;

use crate::StoreError;
use crate::cached::CachedStatements;
use crate::writer::WriteTx;

/// Turns the Instances the triggers of `availability.sql` noted during this command into
/// reindex effects of the command, and forgets them. The index reads each Item's state
/// again, so a change that leaves an Item as available as before only costs a reindex. The
/// effect says so when a rule hid an Item, so that the public's searches leave the record
/// out until its document stops naming it (docs/specs/catalog/opac-visibility.md, item 13).
///
/// # Errors
///
/// Fails if the effects cannot be written.
pub(crate) fn announce(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    let connection = tx.connection();
    connection.execute_cached(
        "INSERT INTO effect_outbox (audit_seq, kind, payload)
         SELECT ?1, ?2, CASE
                WHEN instance_id IN (SELECT instance_id FROM opac_copy_changes)
                THEN json_object('instance', instance_id, 'hid_copy', 1)
                ELSE json_object('instance', instance_id) END
         FROM availability_changes ORDER BY instance_id",
        rusqlite::params![tx.audit_seq(), REINDEX_INSTANCE],
    )?;
    connection.execute_cached("DELETE FROM availability_changes", [])?;
    connection.execute_cached("DELETE FROM opac_copy_changes", [])?;
    connection.execute_cached("DELETE FROM opac_record_changes", [])?;
    Ok(())
}
