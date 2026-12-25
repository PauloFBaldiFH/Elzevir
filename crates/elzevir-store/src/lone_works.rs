// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works with no Instance for their index (docs/specs/catalog/moving.md, item 28):
//! the reindex effects of each command and the documents the indexer reads.

use elzevir_app::lone_works::{LoneWorkDocument, LoneWorkSource, REINDEX_LONE_WORK};
use elzevir_app::search::SearchError;
use elzevir_domain::catalog::WorkId;
use rusqlite::{Connection, OptionalExtension};

use crate::cached::CachedStatements;
use crate::writer::WriteTx;
use crate::{CommandHandler, Store, StoreError};

/// Turns the Works the triggers of `lone_works.sql` noted during this command into reindex
/// effects of the command, and forgets them. A Work this command stored with an Instance
/// never was in the index.
///
/// # Errors
///
/// Fails if the effects cannot be written.
pub(crate) fn announce(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    let connection = tx.connection();
    connection.execute_cached(
        "INSERT INTO effect_outbox (audit_seq, kind, payload)
         SELECT ?1, ?2, json_object('work', work_id) FROM lone_work_changes c
         WHERE born = 0 OR (EXISTS (SELECT 1 FROM works WHERE id = c.work_id)
                            AND NOT EXISTS (SELECT 1 FROM instances WHERE work_id = c.work_id))
         ORDER BY work_id",
        rusqlite::params![tx.audit_seq(), REINDEX_LONE_WORK],
    )?;
    connection.execute_cached("DELETE FROM lone_work_changes", [])?;
    Ok(())
}

/// The document of one Work, `None` when it is gone or has an Instance.
fn document(connection: &Connection, id: WorkId) -> rusqlite::Result<Option<LoneWorkDocument>> {
    let Some((title, title_key)) = connection
        .prepare_cached(
            "SELECT title, sort_key FROM works WHERE id = ?1
               AND NOT EXISTS (SELECT 1 FROM instances WHERE work_id = ?1)",
        )?
        .query_row([id.0], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?
    else {
        return Ok(None);
    };
    let contributors = connection
        .prepare_cached(
            "SELECT agents.heading FROM contributions JOIN agents ON agents.id = agent_id
             WHERE work_id = ?1 ORDER BY position",
        )?
        .query_map([id.0], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(Some(LoneWorkDocument {
        id,
        title,
        title_key,
        contributors,
    }))
}

impl<H: CommandHandler> LoneWorkSource for Store<H>
where
    Store<H>: Send + Sync,
{
    fn lone_works(&self, works: &[WorkId]) -> Result<Vec<LoneWorkDocument>, SearchError> {
        self.readers()
            .read(|connection| {
                works
                    .iter()
                    .filter_map(|work| document(connection, *work).transpose())
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|error| SearchError(error.to_string()))
    }
}
