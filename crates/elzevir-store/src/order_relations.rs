// SPDX-License-Identifier: GPL-3.0-or-later
//! What an order line is related to, on SQLite
//! (docs/specs/interface/relation-map.md, items 15 to 19).

use elzevir_app::invoices::InvoiceId;
use elzevir_app::order_lines::LineId;
use elzevir_app::order_relations::{LinePart, LineRelations, ReceivedOn};
use elzevir_app::purchase_suggestions::SuggestionId;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::late_order::LineWait;
use elzevir_domain::acquisitions::order_line::LineStatus;
use rusqlite::{Connection, OptionalExtension, Row};

use crate::baskets::closed_day;
use crate::late_orders::conversion;
use crate::serial_issues::item_name;

/// The relations of `line`, with at most `shown` parts and Items; `None` when there is no
/// such line.
pub(crate) fn read(
    connection: &Connection,
    line: LineId,
    shown: u32,
) -> rusqlite::Result<Option<LineRelations>> {
    let Some(mut relations) = connection
        .prepare_cached(
            "SELECT b.closed_on, l.status, l.quantity, l.received, l.delivery_on,
                    p.delivery_days, v.name, f.budget_id, s.id, s.title, r.parent_id,
                    r.invoice_id, n.number, r.received_on,
                    (SELECT count(*) FROM order_line_receipts WHERE parent_id = l.id)
             FROM order_lines l
             JOIN baskets b ON b.id = l.basket_id
             JOIN vendors v ON v.id = b.vendor_id
             JOIN funds f ON f.id = l.fund_id
             LEFT JOIN vendor_purchasing p ON p.vendor_id = v.id
             LEFT JOIN order_line_suggestions o ON o.line_id = l.id
             LEFT JOIN suggestions s ON s.id = o.suggestion_id
             LEFT JOIN order_line_receipts r ON r.line_id = l.id
             LEFT JOIN invoices n ON n.id = r.invoice_id
             WHERE l.id = ?1",
        )?
        .query_row([line.0], relations)
        .optional()?
    else {
        return Ok(None);
    };
    relations.parts = connection
        .prepare_cached(
            "SELECT l.id, l.received, r.invoice_id, n.number, r.received_on
             FROM order_line_receipts r
             JOIN order_lines l ON l.id = r.line_id
             LEFT JOIN invoices n ON n.id = r.invoice_id
             WHERE r.parent_id = ?1 ORDER BY l.id DESC LIMIT ?2",
        )?
        .query_map((line.0, shown), |row| {
            Ok(LinePart {
                line: LineId(row.get(0)?),
                received: row.get(1)?,
                on: received_on(row, 2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    relations.items = connection
        .prepare_cached(
            "SELECT items.id, items.barcode, items.inventory_number, items.call_number
             FROM order_line_items o JOIN items ON items.id = o.item_id
             WHERE o.line_id = ?1 ORDER BY items.id LIMIT ?2",
        )?
        .query_map((line.0, shown), item_name)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(relations))
}

/// The invoice, its number and the day, from the columns `at` on.
fn received_on(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<ReceivedOn>> {
    let (invoice, number) = (row.get::<_, Option<i64>>(at)?, row.get(at + 1)?);
    let on = closed_day(row, at + 2)?;
    Ok(match (invoice, number, on) {
        (Some(invoice), Some(number), Some(on)) => Some(ReceivedOn {
            invoice: InvoiceId(invoice),
            number,
            on,
        }),
        _ => None,
    })
}

fn relations(row: &Row<'_>) -> rusqlite::Result<LineRelations> {
    let status: String = row.get(1)?;
    let suggestion = row.get::<_, Option<i64>>(8)?.map(SuggestionId);
    Ok(LineRelations {
        wait: LineWait {
            closed_on: closed_day(row, 0)?,
            status: LineStatus::from_name(&status).ok_or_else(|| conversion(1, &status))?,
            quantity: row.get(2)?,
            received: row.get(3)?,
            delivery_on: closed_day(row, 4)?,
            delivery_days: row.get(5)?,
        },
        vendor: row.get(6)?,
        budget: BudgetId(row.get(7)?),
        suggestion: suggestion.zip(row.get(9)?),
        parent: row.get::<_, Option<i64>>(10)?.map(LineId),
        received: received_on(row, 11)?,
        parts: Vec::new(),
        part_count: usize::try_from(row.get::<_, i64>(14)?).unwrap_or(0),
        items: Vec::new(),
    })
}
