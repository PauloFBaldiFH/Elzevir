// SPDX-License-Identifier: GPL-3.0-or-later
//! The lines received on invoices, as the invoice's page and the vendor's shipments read
//! them (docs/specs/acquisitions/receiving.md, invoices item 9 and receiving item 19).

use std::collections::BTreeMap;

use elzevir_app::baskets::BasketId;
use elzevir_app::invoices::InvoiceId;
use elzevir_app::order_lines::LineId;
use elzevir_app::order_receipts::{
    AwaitingLine, InvoiceLine, LineSuggestion, OrderedItem, ReceiptCount, ReceivedItem,
};
use elzevir_app::suggestion_worklist::WorklistPatron;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_price::Taxed;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::catalog::{
    BranchId, CollectionId, IdentifierKind, InstanceId, ItemId, PolicyId, SublocationId,
};
use elzevir_domain::patron::PatronId;
use rusqlite::types::Type;
use rusqlite::{Connection, Row};

/// The lines received on invoice `invoice`, by basket, then title, then line.
///
/// Koha: `C4::Acquisition::GetInvoiceDetails`, the orders whose `invoiceid` is the
/// invoice's.
pub(crate) fn invoice_lines(
    connection: &Connection,
    invoice: InvoiceId,
) -> Result<Vec<InvoiceLine>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT l.id, r.parent_id, l.basket_id, b.name, l.instance_id,
                coalesce(i.title, d.title, ''), l.fund_id, f.code, l.quantity, l.received,
                r.received_on, l.estimated_tax_included, l.estimated_tax_excluded,
                l.unit_tax_included, l.unit_tax_excluded, coalesce(r.tax_rate, l.tax_rate),
                coalesce(r.tax_value, 0), r.invoice_price, r.invoice_currency, l.row_version
         FROM order_line_receipts r
         JOIN order_lines l ON l.id = r.line_id
         JOIN baskets b ON b.id = l.basket_id
         JOIN funds f ON f.id = l.fund_id
         LEFT JOIN instances i ON i.id = l.instance_id
         LEFT JOIN works w ON w.id = i.work_id
         LEFT JOIN deleted_instances d ON d.id = l.deleted_instance_id
         WHERE r.invoice_id = ?1
         ORDER BY l.basket_id, coalesce(w.sort_key, lower(d.title), ''), i.title COLLATE NAMES, l.id",
    )?;
    statement.query_map([invoice.0], invoice_line)?.collect()
}

fn invoice_line(row: &Row<'_>) -> Result<InvoiceLine, rusqlite::Error> {
    let amount = |at: usize| -> Result<Amount, rusqlite::Error> {
        Amount::from_millionths(row.get(at)?).map_err(|error| conversion(at, Type::Integer, &error))
    };
    let rate: i64 = row.get(15)?;
    let received_on: String = row.get(10)?;
    let invoice_price = match (
        row.get::<_, Option<i64>>(17)?,
        row.get::<_, Option<String>>(18)?,
    ) {
        (Some(price), Some(code)) => Some((
            Amount::from_millionths(price)
                .map_err(|error| conversion(17, Type::Integer, &error))?,
            CurrencyCode::parse(&code).map_err(|error| conversion(18, Type::Text, &error))?,
        )),
        _ => None,
    };
    Ok(InvoiceLine {
        line: LineId(row.get(0)?),
        row_version: row.get(19)?,
        parent: row.get::<_, Option<i64>>(1)?.map(LineId),
        basket: BasketId(row.get(2)?),
        basket_name: row.get(3)?,
        instance: row.get::<_, Option<i64>>(4)?.map(InstanceId),
        title: row.get(5)?,
        fund: FundId(row.get(6)?),
        fund_code: row.get(7)?,
        quantity: row.get(8)?,
        received: row.get(9)?,
        received_on: received_on
            .parse()
            .map_err(|error| conversion(10, Type::Text, &error))?,
        estimated: Taxed {
            included: amount(11)?,
            excluded: amount(12)?,
        },
        unit: Taxed {
            included: amount(13)?,
            excluded: amount(14)?,
        },
        tax_rate: TaxRate::from_ten_thousandths(rate)
            .map_err(|error| conversion(15, Type::Integer, &error))?,
        tax_value: amount(16)?,
        invoice_price,
    })
}

/// The lines of `vendor` that wait to be received: ordered or partly received, or new in
/// a standing basket, with fewer copies received than ordered.
///
/// Koha: `Koha::Acquisition::Orders::filter_by_active`, as `parcel.pl` lists the
/// vendor's pending orders; the rule itself is
/// [`elzevir_domain::acquisitions::receipt::Receivable::awaits`], which the receipt
/// checks again.
pub(crate) fn awaiting_lines(
    connection: &Connection,
    vendor: VendorId,
) -> Result<Vec<AwaitingLine>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT l.id, l.row_version, l.basket_id, b.name, l.instance_id,
                coalesce(i.title, ''),
                (SELECT json_group_array(value) FROM
                    (SELECT value FROM instance_identifiers
                     WHERE instance_id = i.id AND kind = ?2 ORDER BY position)),
                f.code, l.quantity, l.received, l.estimated_tax_included,
                l.estimated_tax_excluded, b.standing, b.items_made
         FROM order_lines l
         JOIN baskets b ON b.id = l.basket_id
         JOIN funds f ON f.id = l.fund_id
         LEFT JOIN instances i ON i.id = l.instance_id
         LEFT JOIN works w ON w.id = i.work_id
         WHERE b.vendor_id = ?1
           AND l.received < l.quantity
           AND (l.status IN ('ordered', 'partial') OR (b.standing AND l.status = 'new'))
         ORDER BY l.basket_id, coalesce(w.sort_key, ''), i.title COLLATE NAMES, l.id",
    )?;
    statement
        .query_map(
            rusqlite::params![vendor.0, i64::from(IdentifierKind::Isbn.code())],
            |row| {
                let amount = |at: usize| -> Result<Amount, rusqlite::Error> {
                    Amount::from_millionths(row.get(at)?)
                        .map_err(|error| conversion(at, Type::Integer, &error))
                };
                Ok(AwaitingLine {
                    line: LineId(row.get(0)?),
                    row_version: row.get(1)?,
                    basket: BasketId(row.get(2)?),
                    basket_name: row.get(3)?,
                    instance: row.get::<_, Option<i64>>(4)?.map(InstanceId),
                    title: row.get(5)?,
                    isbns: serde_json::from_str(&row.get::<_, String>(6)?)
                        .map_err(|error| conversion(6, Type::Text, &error))?,
                    fund_code: row.get(7)?,
                    quantity: row.get(8)?,
                    received: row.get(9)?,
                    estimated: Taxed {
                        included: amount(10)?,
                        excluded: amount(11)?,
                    },
                    standing: row.get(12)?,
                    items_made: row
                        .get::<_, Option<String>>(13)?
                        .as_deref()
                        .and_then(ItemsMade::from_name),
                })
            },
        )?
        .collect()
}

/// The Items of line `line` still on order, with their barcodes and home libraries, by
/// Item (receiving item 16).
pub(crate) fn ordered_items(
    connection: &Connection,
    line: LineId,
) -> Result<Vec<OrderedItem>, rusqlite::Error> {
    connection
        .prepare_cached(
            "SELECT i.id, i.barcode, coalesce(b.name, '')
             FROM order_line_items o
             JOIN items i ON i.id = o.item_id
             LEFT JOIN branches b ON b.id = i.home_branch
             WHERE o.line_id = ?1
             ORDER BY i.id",
        )?
        .query_map([line.0], |row| {
            Ok(OrderedItem {
                id: ItemId(row.get(0)?),
                barcode: row.get(1)?,
                library: row.get(2)?,
            })
        })?
        .collect()
}

/// The Items of the lines received on `invoice`, by Item (receiving items 25 and 26).
pub(crate) fn received_items(
    connection: &Connection,
    invoice: InvoiceId,
) -> Result<Vec<ReceivedItem>, rusqlite::Error> {
    connection
        .prepare_cached(
            "SELECT i.id, i.home_branch, i.sublocation_id, i.collection_id, i.policy_id
             FROM order_line_receipts r
             JOIN order_line_items o ON o.line_id = r.line_id
             JOIN items i ON i.id = o.item_id
             WHERE r.invoice_id = ?1
             ORDER BY i.id",
        )?
        .query_map([invoice.0], |row| {
            Ok(ReceivedItem {
                item: ItemId(row.get(0)?),
                branch: BranchId(row.get(1)?),
                location: row.get::<_, Option<i64>>(2)?.map(SublocationId),
                collection: row.get::<_, Option<i64>>(3)?.map(CollectionId),
                policy: PolicyId(row.get(4)?),
            })
        })?
        .collect()
}

/// The suggestion line `line` was ordered for, with its reader (receiving item 18).
pub(crate) fn line_suggestion(
    connection: &Connection,
    line: LineId,
) -> Result<Option<LineSuggestion>, rusqlite::Error> {
    let Some((id, status)) = crate::order_receipts::linked_suggestion(connection, line)? else {
        return Ok(None);
    };
    connection
        .query_row(
            "SELECT s.title, p.id, p.surname, coalesce(p.preferred_name, p.first_name), p.cardnumber
             FROM suggestions s LEFT JOIN patrons p ON p.id = s.patron_id
             WHERE s.id = ?1",
            [id.0],
            |row| {
                let reader = match row.get::<_, Option<i64>>(1)? {
                    Some(patron) => Some(WorklistPatron {
                        id: PatronId(patron),
                        surname: row.get(2)?,
                        first_name: row.get(3)?,
                        card: row.get(4)?,
                    }),
                    None => None,
                };
                Ok(LineSuggestion {
                    id,
                    title: row.get(0)?,
                    status,
                    reader,
                })
            },
        )
        .map(Some)
}

/// What each of `invoices` received: its records, each counted once, and its copies,
/// for invoices with any receipt.
///
/// Koha: `C4::Acquisition::GetInvoices`, `receivedbiblios` (records of received lines,
/// a deleted record not counted) and `receiveditems`.
pub(crate) fn receipt_counts(
    connection: &Connection,
    invoices: &[InvoiceId],
) -> Result<BTreeMap<InvoiceId, ReceiptCount>, rusqlite::Error> {
    let mut statement = connection.prepare_cached(
        "SELECT count(DISTINCT l.instance_id), coalesce(sum(l.received), 0)
         FROM order_line_receipts r
         JOIN order_lines l ON l.id = r.line_id
         WHERE r.invoice_id = ?1",
    )?;
    let mut counts = BTreeMap::new();
    for invoice in invoices {
        let (records, copies): (i64, i64) =
            statement.query_row([invoice.0], |row| Ok((row.get(0)?, row.get(1)?)))?;
        if records > 0 || copies > 0 {
            counts.insert(
                *invoice,
                ReceiptCount {
                    records: usize::try_from(records).unwrap_or(usize::MAX),
                    copies,
                },
            );
        }
    }
    Ok(counts)
}

fn conversion(column: usize, kind: Type, error: &impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, kind, error.to_string().into())
}
