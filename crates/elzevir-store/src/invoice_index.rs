// SPDX-License-Identifier: GPL-3.0-or-later
//! Invoices for the acquisitions' search index (docs/specs/acquisitions/receiving.md,
//! item 10): the reindex effects of each command and the documents the indexer reads.

use elzevir_app::acquisition_search::{
    InvoiceDocument, InvoiceDocuments, REINDEX_INVOICE, SuggestionDocument,
};
use elzevir_app::invoices::InvoiceId;
use elzevir_app::purchase_files::PurchaseOwner;
use elzevir_app::search::SearchError;
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::writer::WriteTx;
use crate::{CommandHandler, Store, StoreError};

/// Turns the invoices the triggers of `invoice_index.sql` noted during this command into
/// reindex effects of the command, and forgets them.
///
/// # Errors
///
/// Fails if the effects cannot be written.
pub(crate) fn announce(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    let connection = tx.connection();
    connection.execute_cached(
        "INSERT INTO effect_outbox (audit_seq, kind, payload)
         SELECT ?1, ?2, json_object('invoice', invoice_id)
         FROM (SELECT DISTINCT invoice_id FROM invoice_changes) ORDER BY invoice_id",
        params![tx.audit_seq(), REINDEX_INVOICE],
    )?;
    connection.execute_cached("DELETE FROM invoice_changes", [])?;
    Ok(())
}

/// The document of one invoice, `None` once it is gone.
///
/// Koha: `C4::Acquisition::GetInvoices` matches `biblio.title`, `biblio.author`,
/// `biblioitems.publishercode` and the ISBN, EAN or ISSN of the records received on the
/// invoice; the main author here is the Work's first contributor.
fn document(connection: &Connection, id: InvoiceId) -> rusqlite::Result<Option<InvoiceDocument>> {
    let Some(mut document) = connection
        .prepare_cached(
            "SELECT n.number, v.name FROM invoices n JOIN vendors v ON v.id = n.vendor_id
             WHERE n.id = ?1",
        )?
        .query_row([id.0], |row| {
            Ok(InvoiceDocument {
                id,
                number: row.get(0)?,
                vendor_name: row.get(1)?,
                records: Vec::new(),
                own: Vec::new(),
                isbns: Vec::new(),
            })
        })
        .optional()?
    else {
        return Ok(None);
    };
    document.own = crate::purchase_fields::searched(connection, PurchaseOwner::Invoice(id))?;
    let mut records = connection.prepare_cached(
        "SELECT DISTINCT i.id, i.title,
             (SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
              WHERE c.work_id = i.work_id ORDER BY c.is_primary DESC, c.position LIMIT 1),
             i.publisher
         FROM order_line_receipts r
         JOIN order_lines l ON l.id = r.line_id
         JOIN instances i ON i.id = l.instance_id
         WHERE r.invoice_id = ?1
         ORDER BY i.id",
    )?;
    let found = records
        .query_map([id.0], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                [
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ],
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut isbns = connection.prepare_cached(
        "SELECT value FROM instance_identifiers WHERE instance_id = ?1 AND kind = ?2
         ORDER BY position",
    )?;
    for (record, texts) in found {
        document.records.extend(
            texts
                .into_iter()
                .flatten()
                .filter(|text| !text.trim().is_empty()),
        );
        for isbn in isbns.query_map(
            params![record, i64::from(IdentifierKind::Isbn.code())],
            |row| row.get::<_, String>(0),
        )? {
            let key = SuggestionDocument::isbn_key(&isbn?);
            if !key.is_empty() && !document.isbns.contains(&key) {
                document.isbns.push(key);
            }
        }
    }
    Ok(Some(document))
}

impl<H: CommandHandler> InvoiceDocuments for Store<H>
where
    Store<H>: Send + Sync,
{
    fn invoice_documents(
        &self,
        ids: &[InvoiceId],
    ) -> Result<Vec<(InvoiceId, Option<InvoiceDocument>)>, SearchError> {
        self.readers()
            .read(|c| {
                ids.iter()
                    .map(|id| Ok((*id, document(c, *id)?)))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|error| SearchError(error.to_string()))
    }

    fn invoices_of_records(&self, records: &[InstanceId]) -> Result<Vec<InvoiceId>, SearchError> {
        self.readers()
            .read(|c| {
                let mut invoices = c.prepare_cached(
                    "SELECT DISTINCT r.invoice_id FROM order_line_receipts r
                     JOIN order_lines l ON l.id = r.line_id
                     WHERE l.instance_id = ?1 AND r.invoice_id IS NOT NULL
                     ORDER BY r.invoice_id",
                )?;
                let mut found = Vec::new();
                for record in records {
                    for invoice in invoices.query_map([record.0], |row| row.get(0))? {
                        found.push(InvoiceId(invoice?));
                    }
                }
                Ok::<_, rusqlite::Error>(found)
            })
            .map_err(|error| SearchError(error.to_string()))
    }
}
