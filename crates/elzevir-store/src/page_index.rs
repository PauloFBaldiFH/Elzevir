// SPDX-License-Identifier: GPL-3.0-or-later
//! The published OPAC pages for the pages' search index
//! (docs/specs/interface/page-builder.md, item 34): the effect each change to the contents
//! leaves, and the documents the indexer reads.

use elzevir_app::contents::{ContentBody, ContentFormat, ContentId};
use elzevir_app::page_search::{PageSearchDocument, PageSearchDocuments, REINDEX_PAGES};
use elzevir_app::search::SearchError;
use rusqlite::types::Type;

use crate::writer::WriteTx;
use crate::{CommandHandler, Store, StoreError};

/// Leaves the effect that has the pages' index built again after this command.
///
/// # Errors
///
/// Fails if the effect cannot be written.
pub(crate) fn announce(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    tx.connection().execute(
        "INSERT INTO effect_outbox (audit_seq, kind, payload) VALUES (?1, ?2, '{}')",
        rusqlite::params![tx.audit_seq(), REINDEX_PAGES],
    )?;
    Ok(())
}

impl<H: CommandHandler> PageSearchDocuments for Store<H>
where
    Store<H>: Send + Sync,
{
    fn page_search_documents(&self) -> Result<Vec<PageSearchDocument>, SearchError> {
        self.readers()
            .read(|c| {
                let mut elsewhere = crate::content_translations::page_words(c)?;
                let mut statement = c.prepare(
                    "SELECT id, title, body, format FROM contents
                     WHERE kind = 'page' AND state = 'published' AND audience IN ('opac', 'both')
                     ORDER BY id",
                )?;
                statement
                    .query_map([], |row| {
                        let format: String = row.get(3)?;
                        let format = ContentFormat::from_name(&format).ok_or_else(|| {
                            rusqlite::Error::FromSqlConversionFailure(3, Type::Text, format.into())
                        })?;
                        let stored: String = row.get(2)?;
                        let body = ContentBody::read(format, &stored).map_err(|error| {
                            rusqlite::Error::FromSqlConversionFailure(2, Type::Text, error.into())
                        })?;
                        let id = ContentId(row.get(0)?);
                        let mut text = body.search_text();
                        text.push_str(&elsewhere.remove(&id).unwrap_or_default());
                        Ok(PageSearchDocument {
                            id,
                            title: row.get(1)?,
                            text,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|e: rusqlite::Error| SearchError(e.to_string()))
    }
}
