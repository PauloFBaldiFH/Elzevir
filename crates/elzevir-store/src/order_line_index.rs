// SPDX-License-Identifier: GPL-3.0-or-later
//! Order lines for the acquisitions' search index (docs/specs/acquisitions/orders.md,
//! item 23): the reindex effects of each command and the documents the indexer reads.

use elzevir_app::acquisition_search::{
    LineDocument, LineDocuments, REINDEX_ORDER_LINE, SuggestionDocument,
};
use elzevir_app::baskets::BasketId;
use elzevir_app::order_lines::{FoundLine, LineId};
use elzevir_app::purchase_files::PurchaseOwner;
use elzevir_app::search::SearchError;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::writer::WriteTx;
use crate::{CommandHandler, Store, StoreError};

/// Turns the lines the triggers of `order_line_index.sql` noted during this command into
/// reindex effects of the command, and forgets them.
///
/// # Errors
///
/// Fails if the effects cannot be written.
pub(crate) fn announce(tx: &WriteTx<'_>) -> Result<(), StoreError> {
    let connection = tx.connection();
    connection.execute_cached(
        "INSERT INTO effect_outbox (audit_seq, kind, payload)
         SELECT ?1, ?2, json_object('line', line_id)
         FROM (SELECT DISTINCT line_id FROM order_line_changes) ORDER BY line_id",
        params![tx.audit_seq(), REINDEX_ORDER_LINE],
    )?;
    connection.execute_cached("DELETE FROM order_line_changes", [])?;
    Ok(())
}

/// The document of one line, `None` once it is gone.
fn document(connection: &Connection, id: LineId) -> rusqlite::Result<Option<LineDocument>> {
    let Some((record, mut document)) = connection
        .prepare_cached(
            "SELECT l.instance_id, coalesce(i.title, d.title, ''), l.basket_id, b.name, v.name,
                    l.fund_id, l.status, b.created_on
             FROM order_lines l
             JOIN baskets b ON b.id = l.basket_id
             JOIN vendors v ON v.id = b.vendor_id
             LEFT JOIN instances i ON i.id = l.instance_id
             LEFT JOIN deleted_instances d ON d.id = l.deleted_instance_id
             WHERE l.id = ?1",
        )?
        .query_row([id.0], |row| {
            let status: String = row.get(6)?;
            let status = LineStatus::from_name(&status).ok_or_else(|| {
                rusqlite::Error::FromSqlConversionFailure(6, Type::Text, status.into())
            })?;
            Ok((
                row.get::<_, Option<i64>>(0)?,
                LineDocument {
                    id,
                    title: row.get(1)?,
                    isbns: Vec::new(),
                    basket: BasketId(row.get(2)?),
                    basket_name: row.get(3)?,
                    vendor_name: row.get(4)?,
                    own: Vec::new(),
                    fund: FundId(row.get(5)?),
                    status,
                    ordered_on: crate::baskets::day(row, 7)?,
                },
            ))
        })
        .optional()?
    else {
        return Ok(None);
    };
    document.own =
        crate::purchase_fields::searched(connection, PurchaseOwner::Basket(document.basket))?;
    if let Some(record) = record {
        document.isbns = connection
            .prepare_cached(
                "SELECT value FROM instance_identifiers WHERE instance_id = ?1 AND kind = ?2
                 ORDER BY position",
            )?
            .query_map(
                params![record, i64::from(IdentifierKind::Isbn.code())],
                |row| row.get::<_, String>(0),
            )?
            .map(|isbn| isbn.map(|isbn| SuggestionDocument::isbn_key(&isbn)))
            .filter(|isbn| isbn.as_ref().map_or(true, |isbn| !isbn.is_empty()))
            .collect::<rusqlite::Result<Vec<String>>>()?;
    }
    Ok(Some(document))
}

/// The lines `ids` that still exist, in the order given, as a search lists them.
pub(crate) fn found(connection: &Connection, ids: &[LineId]) -> rusqlite::Result<Vec<FoundLine>> {
    let mut read = connection.prepare_cached(
        "SELECT coalesce(i.title, d.title, ''), l.basket_id, b.name, b.vendor_id, v.name,
                f.code, l.status, l.quantity, l.received, b.created_on
         FROM order_lines l
         JOIN baskets b ON b.id = l.basket_id
         JOIN vendors v ON v.id = b.vendor_id
         JOIN funds f ON f.id = l.fund_id
         LEFT JOIN instances i ON i.id = l.instance_id
         LEFT JOIN deleted_instances d ON d.id = l.deleted_instance_id
         WHERE l.id = ?1",
    )?;
    let mut found = Vec::with_capacity(ids.len());
    for &id in ids {
        let line = read
            .query_row([id.0], |row| {
                let status: String = row.get(6)?;
                let status = LineStatus::from_name(&status).ok_or_else(|| {
                    rusqlite::Error::FromSqlConversionFailure(6, Type::Text, status.into())
                })?;
                Ok(FoundLine {
                    id,
                    title: row.get(0)?,
                    basket: BasketId(row.get(1)?),
                    basket_name: row.get(2)?,
                    vendor: VendorId(row.get(3)?),
                    vendor_name: row.get(4)?,
                    fund_code: row.get(5)?,
                    status,
                    quantity: row.get(7)?,
                    received: row.get(8)?,
                    ordered_on: crate::baskets::day(row, 9)?,
                })
            })
            .optional()?;
        found.extend(line);
    }
    Ok(found)
}

/// How many lines buy each of `records` that any line buys (item 24).
pub(crate) fn record_counts(
    connection: &Connection,
    records: &[InstanceId],
) -> rusqlite::Result<std::collections::BTreeMap<InstanceId, usize>> {
    let mut count =
        connection.prepare_cached("SELECT count(*) FROM order_lines WHERE instance_id = ?1")?;
    let mut counts = std::collections::BTreeMap::new();
    for &record in records {
        let lines: i64 = count.query_row([record.0], |row| row.get(0))?;
        if let Ok(lines @ 1..) = usize::try_from(lines) {
            counts.insert(record, lines);
        }
    }
    Ok(counts)
}

/// Every line that buys `record`, by vendor name without case and then oldest first
/// (item 24).
///
/// Koha: `catalogue/detail.pl`, the acquisition details, `order_by` the vendor.
pub(crate) fn record_lines(
    connection: &Connection,
    record: InstanceId,
) -> rusqlite::Result<Vec<FoundLine>> {
    let mut statement = connection.prepare_cached(
        "SELECT l.id FROM order_lines l
         JOIN baskets b ON b.id = l.basket_id
         JOIN vendors v ON v.id = b.vendor_id
         WHERE l.instance_id = ?1
         ORDER BY v.name COLLATE NAMES, l.id",
    )?;
    let ids: Vec<LineId> = statement
        .query_map([record.0], |row| Ok(LineId(row.get(0)?)))?
        .collect::<rusqlite::Result<_>>()?;
    found(connection, &ids)
}

impl<H: CommandHandler> LineDocuments for Store<H>
where
    Store<H>: Send + Sync,
{
    fn line_documents(
        &self,
        ids: &[LineId],
    ) -> Result<Vec<(LineId, Option<LineDocument>)>, SearchError> {
        self.readers()
            .read(|c| {
                ids.iter()
                    .map(|id| Ok((*id, document(c, *id)?)))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .map_err(|error| SearchError(error.to_string()))
    }

    fn lines_of_records(&self, records: &[InstanceId]) -> Result<Vec<LineId>, SearchError> {
        self.readers()
            .read(|c| {
                let mut lines = c.prepare_cached(
                    "SELECT id FROM order_lines WHERE instance_id = ?1 ORDER BY id",
                )?;
                let mut found = Vec::new();
                for record in records {
                    for line in lines.query_map([record.0], |row| row.get(0))? {
                        found.push(LineId(line?));
                    }
                }
                Ok::<_, rusqlite::Error>(found)
            })
            .map_err(|error| SearchError(error.to_string()))
    }
}
