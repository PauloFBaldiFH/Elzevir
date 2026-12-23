// SPDX-License-Identifier: GPL-3.0-or-later
//! The subscription an order line pays for (docs/specs/acquisitions/orders.md, item 25;
//! Koha: `aqorders.subscriptionid`): the line buys the subscription's record, makes no
//! Items, and is the only line not yet received for it.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::invoices::InvoiceId;
use elzevir_app::order_lines::{LineChangeRefusal, LineId, PaidLine, SubscriptionOrder};
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::InstanceId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: LineChangeRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::OrderLines(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The record of `subscription`, or `None` when there is no such subscription.
fn record_of(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Option<InstanceId>> {
    connection
        .query_row(
            "SELECT instance_id FROM subscriptions WHERE id = ?1",
            [subscription.0],
            |row| row.get(0).map(InstanceId),
        )
        .optional()
}

/// Whether a line not cancelled and with no copy received pays for `subscription`.
///
/// Koha: `C4::Serials::subscriptionCurrentlyOnOrder`, which counts the orders with no
/// day received and no day cancelled.
fn on_order(connection: &Connection, subscription: SubscriptionId) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS(
             SELECT 1 FROM order_line_subscriptions s
             JOIN order_lines l ON l.id = s.line_id
             WHERE s.subscription_id = ?1 AND l.received = 0 AND l.status <> ?2)",
        params![subscription.0, LineStatus::Cancelled.as_str()],
        |row| row.get(0),
    )
}

/// The vendor `subscription` is bought through, if it names one.
fn vendor_of(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Option<i64>> {
    connection
        .query_row(
            "SELECT vendor_id FROM subscription_vendors WHERE subscription_id = ?1",
            [subscription.0],
            |row| row.get(0),
        )
        .optional()
}

/// Refuses an unknown subscription, one of another record than `instance`, one bought
/// through another vendor than the basket's `vendor`, and one that is already on order.
///
/// Koha: `acqui/newordersubscription.pl` offers "Order" only for a subscription with no
/// vendor or the basket's, and marks the one already on order.
pub(crate) fn check(
    connection: &Connection,
    subscription: SubscriptionId,
    instance: InstanceId,
    vendor: i64,
) -> Checked<()> {
    match record_of(connection, subscription).map_err(storage)? {
        None => Err(refused(LineChangeRefusal::UnknownSubscription(
            subscription,
        ))),
        Some(record) if record != instance => {
            Err(refused(LineChangeRefusal::SubscriptionOtherRecord))
        }
        Some(_)
            if vendor_of(connection, subscription)
                .map_err(storage)?
                .is_some_and(|named| named != vendor) =>
        {
            Err(refused(LineChangeRefusal::SubscriptionOtherVendor))
        }
        Some(_) if on_order(connection, subscription).map_err(storage)? => {
            Err(refused(LineChangeRefusal::SubscriptionOnOrder))
        }
        Some(_) => Ok(()),
    }
}

/// Records that `line` pays for `subscription`.
pub(crate) fn link(
    connection: &Connection,
    line: LineId,
    subscription: SubscriptionId,
) -> Checked<()> {
    connection
        .execute(
            "INSERT INTO order_line_subscriptions (line_id, subscription_id) VALUES (?1, ?2)",
            params![line.0, subscription.0],
        )
        .map_err(storage)?;
    Ok(())
}

/// The subscription `line` pays for, if any.
pub(crate) fn of(connection: &Connection, line: LineId) -> Checked<Option<SubscriptionId>> {
    connection
        .query_row(
            "SELECT subscription_id FROM order_line_subscriptions WHERE line_id = ?1",
            [line.0],
            |row| row.get(0).map(SubscriptionId),
        )
        .optional()
        .map_err(storage)
}

/// Gives the copy `to` of line `from` the subscription `from` pays for, if any: Koha's
/// `TransferOrder` and `duplicate_to` copy the whole row, `subscriptionid` included.
pub(crate) fn copy(connection: &Connection, from: LineId, to: LineId) -> Checked<()> {
    connection
        .execute(
            "INSERT INTO order_line_subscriptions (line_id, subscription_id)
             SELECT ?2, subscription_id FROM order_line_subscriptions WHERE line_id = ?1",
            params![from.0, to.0],
        )
        .map_err(storage)?;
    Ok(())
}

/// What a new line for `subscription` starts from, or `None` when there is no such
/// subscription. The last line received is the one with copies received that was received
/// on the latest day, then the one with the highest number, as Koha sorts by `datereceived`
/// and `ordernumber`. A line brought from Koha received without an invoice keeps no day
/// (receiving.md, item 21), so it comes after the lines that have one.
///
/// Koha: `acqui/neworderempty.pl` with `from_subscriptionid`.
pub(crate) fn subscription_order(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Option<SubscriptionOrder>> {
    let Some(instance) = record_of(connection, subscription)? else {
        return Ok(None);
    };
    let last: Option<i64> = connection
        .query_row(
            "SELECT s.line_id FROM order_line_subscriptions s
                 JOIN order_lines l ON l.id = s.line_id
                 LEFT JOIN order_line_receipts r ON r.line_id = s.line_id
                 WHERE s.subscription_id = ?1 AND l.received > 0
                 ORDER BY r.received_on DESC NULLS LAST, s.line_id DESC
                 LIMIT 1",
            [subscription.0],
            |row| row.get(0),
        )
        .optional()?;
    let last_received = match last {
        Some(line) => crate::order_lines::read_line(connection, LineId(line))?,
        None => None,
    };
    Ok(Some(SubscriptionOrder {
        instance,
        on_order: on_order(connection, subscription)?,
        last_received,
    }))
}

/// Every line that pays for `subscription`, cancelled ones too, newest first: the latest
/// created, then the highest number, where Koha sorts by the order's `timestamp`.
///
/// Koha: `serials/subscription-detail.pl`, which lists every order of the subscription.
pub(crate) fn subscription_lines(
    connection: &Connection,
    subscription: SubscriptionId,
) -> rusqlite::Result<Vec<PaidLine>> {
    let mut statement = connection.prepare(
        "SELECT l.id, b.name, v.id, v.number FROM order_line_subscriptions s
             JOIN order_lines l ON l.id = s.line_id
             JOIN baskets b ON b.id = l.basket_id
             LEFT JOIN order_line_receipts r ON r.line_id = l.id
             LEFT JOIN invoices v ON v.id = r.invoice_id
             WHERE s.subscription_id = ?1
             ORDER BY l.created_on DESC, l.id DESC",
    )?;
    let found = statement
        .query_map([subscription.0], |row| {
            let invoice = row
                .get::<_, Option<i64>>(2)?
                .map(|id| Ok::<_, rusqlite::Error>((InvoiceId(id), row.get(3)?)))
                .transpose()?;
            Ok((LineId(row.get(0)?), row.get::<_, String>(1)?, invoice))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut paid = Vec::with_capacity(found.len());
    for (id, basket_name, invoice) in found {
        if let Some(line) = crate::order_lines::read_line(connection, id)? {
            paid.push(PaidLine {
                line,
                basket_name,
                invoice,
            });
        }
    }
    Ok(paid)
}
