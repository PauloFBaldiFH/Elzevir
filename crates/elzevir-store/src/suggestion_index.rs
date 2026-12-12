// SPDX-License-Identifier: GPL-3.0-or-later
//! Purchase suggestions for the acquisitions' search index
//! (docs/specs/acquisitions/suggestions.md, item 25): the reindex effects of each command
//! and the documents the indexer reads.

use elzevir_app::acquisition_search::{
    REINDEX_SUGGESTION, SuggestionDocument, SuggestionDocuments,
};
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_app::search::SearchError;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::suggestion::SuggestionStatus;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension};

use crate::cached::CachedStatements;
use crate::writer::WriteTx;
use crate::{CommandHandler, Store, StoreError};

/// Turns the suggestions the triggers of `suggestion_index.sql` noted during this command
/// into reindex effects of the command, and forgets them.
///
/// # Errors
///
/// Fails if the effects cannot be written.
pub(crate) fn announce(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    let connection = tx.connection();
    connection.execute_cached(
        "INSERT INTO effect_outbox (audit_seq, kind, payload)
         SELECT ?1, ?2, json_object('suggestion', suggestion_id)
         FROM suggestion_changes ORDER BY suggestion_id",
        rusqlite::params![tx.audit_seq(), REINDEX_SUGGESTION],
    )?;
    connection.execute_cached("DELETE FROM suggestion_changes", [])?;
    Ok(())
}

/// The document of one suggestion, `None` once it is gone.
fn document(
    connection: &Connection,
    id: SuggestionId,
) -> rusqlite::Result<Option<SuggestionDocument>> {
    connection
        .prepare_cached(
            "SELECT title, author, publisher, series, isbn, status, branch_id, archived
             FROM suggestions WHERE id = ?1",
        )?
        .query_row([id.0], |row| {
            let status: String = row.get(5)?;
            let status = SuggestionStatus::from_name(&status).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(5, Type::Text, status.into())
            })?;
            Ok(SuggestionDocument {
                id,
                title: row.get(0)?,
                author: row.get(1)?,
                publisher: row.get(2)?,
                series: row.get(3)?,
                isbn: row
                    .get::<_, Option<String>>(4)?
                    .map(|isbn| SuggestionDocument::isbn_key(&isbn)),
                status,
                branch: row.get::<_, Option<i64>>(6)?.map(BranchId),
                archived: row.get(7)?,
            })
        })
        .optional()
}

impl<H: CommandHandler> SuggestionDocuments for Store<H>
where
    Store<H>: Send + Sync,
{
    fn suggestion_documents(
        &self,
        ids: &[SuggestionId],
    ) -> Result<Vec<(SuggestionId, Option<SuggestionDocument>)>, SearchError> {
        self.readers()
            .read(|c| {
                ids.iter()
                    .map(|id| Ok((*id, document(c, *id)?)))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|error| SearchError(error.to_string()))
    }
}
