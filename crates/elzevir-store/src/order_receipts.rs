// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving order lines into an invoice on SQLite (docs/specs/acquisitions/receiving.md,
//! items 11 to 15).
//!
//! Which lines wait and whether a receipt splits one are decided by
//! [`elzevir_domain::acquisitions::receipt::Receivable`], the prices by
//! [`elzevir_domain::acquisitions::receiving_price`]; the line, its basket, its vendor,
//! the invoice, the fund and the currency are read here, in the command's transaction.

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::commands::WriteCommand;
use elzevir_app::holds::HoldId;
use elzevir_app::invoices::{InvoiceChangeRefusal, InvoiceCommand, InvoiceId, InvoiceOutput};
use elzevir_app::order_lines::LineId;
use std::collections::BTreeSet;

use elzevir_app::commands::WriteRefusal;
use elzevir_app::order_line_items::{ItemsRefusal, LineCopies, ON_ORDER, OrderItems};
use elzevir_app::order_lines::LineChangeRefusal;
use elzevir_app::order_receipts::{
    LineReceipt, MAX_RECEIPT_NOTE, ReceiptPrice, Received, SuggestionReceived, ticked_items,
};
use elzevir_app::purchase_suggestions::{MAX_REASON_CHARS, SuggestionId};
use elzevir_app::staff::StaffId;
use elzevir_app::vendors::VendorId;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::currency::{CurrencyCode, ExchangeRate};
use elzevir_domain::acquisitions::distribution::{BranchCopies, Distribution};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::order_price::Taxed;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::receipt::{ReceiptShape, Receivable, check_day};
use elzevir_domain::acquisitions::receiving_price::{
    Receiving, ReceivingPrices, invoice_price, ordering_tax_value, receiving_prices,
    receiving_tax_value,
};
use elzevir_domain::catalog::{IdentifierKind, InstanceId, ItemId, isbn13};
use elzevir_domain::suggestion::SuggestionStatus;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::record_changed;
use crate::invoices::{Checked, refused, storage};
use crate::next_id::next_id;
use crate::order_line_items::{make_each, make_received};
use crate::suggestion_worklist::set_status;
use crate::titles_to_catalog::{Arrival, announce_first_copy};
use crate::{CommandFailed, WriteTx, order_line_branches};

/// What a receipt reads of the line, its basket and its vendor.
struct Line {
    row_version: i64,
    /// The record bought, whose Items a receipt changes.
    instance: Option<InstanceId>,
    vendor: VendorId,
    fund: FundId,
    receivable: Receivable,
    estimated: Taxed,
    /// The unit price without tax stored on the line.
    unit_excluded: Amount,
    /// The tax rate on ordering.
    ordering_rate: TaxRate,
    /// The tax rate on receiving a receipt left on the line, if any.
    receiving_rate: Option<TaxRate>,
    invoice_includes_tax: bool,
    /// When the basket makes its Items, none for the library's moment.
    items_made: Option<ItemsMade>,
    /// Whether the line pays for a subscription, whose issues make its Items (item 17).
    subscription: bool,
    /// The day the line was entered in its basket.
    entered: Date,
}

/// The price kept and the invoice price with its currency, empty for the active one.
struct Priced {
    /// The unit price as typed, in the active currency (Koha's `unitprice` parameter).
    typed: Amount,
    prices: ReceivingPrices,
    invoice_price: Amount,
    invoice_currency: Option<CurrencyCode>,
}

/// Receives `receipt` (item 12): the line in full, or split in two.
pub(crate) fn receive(tx: &WriteTx<'_>, receipt: &LineReceipt) -> Checked<InvoiceOutput> {
    let connection = tx.connection();
    if receipt.note.trim().chars().count() > MAX_RECEIPT_NOTE {
        return Err(refused(InvoiceChangeRefusal::NoteTooLong));
    }
    if receipt.suggestion.as_ref().is_some_and(|suggestion| {
        suggestion
            .reason
            .as_deref()
            .is_some_and(|reason| reason.trim().chars().count() > MAX_REASON_CHARS)
    }) {
        return Err(refused(InvoiceChangeRefusal::SuggestionReasonTooLong));
    }
    let invoice = crate::invoices::current(connection, receipt.invoice, receipt.invoice_version)?;
    if invoice.state.closed_on().is_some() {
        return Err(refused(InvoiceChangeRefusal::InvoiceClosed));
    }
    let line = read_line(connection, receipt.line)?;
    if line.row_version != receipt.line_version {
        let repeated = already_recorded(
            tx,
            receipt.line,
            |command| matches!(command, InvoiceCommand::Receive(recorded) if receipt.repeats(recorded)),
        )?;
        return Err(refused(if repeated {
            InvoiceChangeRefusal::AlreadyReceived
        } else {
            InvoiceChangeRefusal::LineStale
        }));
    }
    if line.vendor != invoice.vendor {
        return Err(refused(InvoiceChangeRefusal::OtherVendor));
    }
    if let Some(today) = receipt.today {
        check_day(receipt.received_on, today, line.entered, receipt.early).map_err(refused)?;
    }
    let shape = line.receivable.receive(receipt.copies).map_err(refused)?;
    if receipt.fund != line.fund {
        check_fund(connection, tx.actor(), receipt.fund)?;
    }
    let on_order = items_on_order(connection, receipt.line).map_err(storage)?;
    let ticked = ticked_items(&on_order, &receipt.items, receipt.copies).map_err(refused)?;
    let made = made_now(&line, &receipt.made)?;
    let came = branches_that_came(connection, receipt, made, &ticked)?;
    let priced = priced(connection, receipt, &line)?;
    let split = match shape {
        ReceiptShape::InFull => {
            in_full(connection, receipt, &priced)?;
            None
        }
        ReceiptShape::Split { left, quantity } => {
            let child = split(connection, receipt, &line, &priced, (left, quantity))?;
            share_out(connection, (receipt.line, left), (child, quantity), &came)?;
            Some(child)
        }
    };
    let received = split.unwrap_or(receipt.line);
    if let (Some(copies), Some(instance)) = (made, line.instance) {
        match copies {
            Made::Same(copies) => make_received(
                connection,
                received,
                instance,
                copies,
                (&came, receipt.copies),
            ),
            Made::Each(each) if each.len() == usize::from(receipt.copies) => {
                make_each(connection, received, instance, (each, 0))
            }
            Made::Each(_) => Err(refused(InvoiceChangeRefusal::Items(ItemsRefusal::Missing))),
        }
        .map_err(items_refused)?;
    }
    receive_items(tx, receipt, &priced, received, &ticked)?;
    crate::order_arrivals::tell(connection, received, tx.actor()).map_err(storage)?;
    let holds = match &receipt.suggestion {
        Some(received) => make_available(tx, receipt.line, line.instance, received)?,
        None => Vec::new(),
    };
    if let Some(instance) = line.instance
        && (!on_order.is_empty() || made.is_some())
    {
        record_changed(tx, instance).map_err(CommandFailed::from)?;
    }
    if let Some(instance) = line.instance.filter(|_| !line.subscription) {
        let arrival = Arrival::Line(received.0);
        announce_first_copy(tx, instance, arrival, receipt.received_on)?;
    }
    Ok(InvoiceOutput::Received(Received {
        line: (receipt.line, line.row_version + 1),
        split,
        holds,
    }))
}

/// Whether the account of this command already recorded, for order line `line`, a command
/// that `same` recognizes: the version it read is stale because of its own earlier
/// sending, not because of someone else (docs/specs/acquisitions/receiving.md, "A
/// confirmation sent twice"). A command carries the versions the person read, so an equal
/// one in the line's history can only be the same confirmation sent before.
pub(crate) fn already_recorded(
    tx: &WriteTx<'_>,
    line: LineId,
    same: impl Fn(&InvoiceCommand) -> bool,
) -> Checked<bool> {
    // The system has no account to repeat itself as.
    let Some(actor) = tx.actor() else {
        return Ok(false);
    };
    let mut statement = tx
        .connection()
        .prepare_cached(
            "SELECT a.command
             FROM audit_entities e
             JOIN audit_log a ON a.seq = e.audit_seq
             WHERE e.entity_kind = ?1 AND e.entity_id = ?2 AND a.actor = ?3 AND a.seq < ?4
             ORDER BY a.seq DESC",
        )
        .map_err(storage)?;
    let recorded = statement
        .query_map(
            params![
                AuditEntity::OrderLine.number(),
                line.0,
                actor,
                tx.audit_seq()
            ],
            |row| row.get::<_, String>(0),
        )
        .map_err(storage)?;
    for command in recorded {
        // An entry that no longer reads as a command is not this one.
        if let Ok(WriteCommand::Invoices(command)) =
            serde_json::from_str::<WriteCommand>(&command.map_err(storage)?)
            && same(&command)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn read_line(connection: &Connection, id: LineId) -> Checked<Line> {
    let found = connection
        .query_row(
            "SELECT l.row_version, l.instance_id, b.vendor_id, l.fund_id, l.status, l.quantity, l.received,
                 b.standing, l.estimated_tax_included, l.estimated_tax_excluded,
                 l.unit_tax_excluded, l.tax_rate, r.tax_rate,
                 coalesce(p.invoice_includes_tax, 1), b.items_made,
                 EXISTS (SELECT 1 FROM order_line_subscriptions s WHERE s.line_id = l.id),
                 l.created_on
             FROM order_lines l
             JOIN baskets b ON b.id = l.basket_id
             LEFT JOIN vendor_purchasing p ON p.vendor_id = b.vendor_id
             LEFT JOIN order_line_receipts r ON r.line_id = l.id
             WHERE l.id = ?1",
            [id.0],
            |row| {
                let amount = |at: usize| -> rusqlite::Result<Amount> {
                    Amount::from_millionths(row.get(at)?).map_err(|error| conversion(at, &error))
                };
                let rate = |at: usize| -> rusqlite::Result<Option<TaxRate>> {
                    row.get::<_, Option<i64>>(at)?
                        .map(|rate| {
                            TaxRate::from_ten_thousandths(rate)
                                .map_err(|error| conversion(at, &error))
                        })
                        .transpose()
                };
                let status: String = row.get(4)?;
                let count = |at: usize| -> rusqlite::Result<u16> {
                    u16::try_from(row.get::<_, i64>(at)?).map_err(|error| conversion(at, &error))
                };
                Ok(Line {
                    row_version: row.get(0)?,
                    instance: row.get::<_, Option<i64>>(1)?.map(InstanceId),
                    vendor: VendorId(row.get(2)?),
                    fund: FundId(row.get(3)?),
                    receivable: Receivable {
                        status: LineStatus::from_name(&status)
                            .ok_or_else(|| conversion(4, &status))?,
                        quantity: count(5)?,
                        received: count(6)?,
                        standing: row.get(7)?,
                    },
                    estimated: Taxed {
                        included: amount(8)?,
                        excluded: amount(9)?,
                    },
                    unit_excluded: amount(10)?,
                    ordering_rate: rate(11)?.ok_or_else(|| conversion(11, &"no tax rate"))?,
                    receiving_rate: rate(12)?,
                    invoice_includes_tax: row.get(13)?,
                    items_made: row
                        .get::<_, Option<String>>(14)?
                        .as_deref()
                        .and_then(ItemsMade::from_name),
                    subscription: row.get(15)?,
                    entered: crate::baskets::day(row, 16)?,
                })
            },
        )
        .optional()
        .map_err(storage)?;
    found.ok_or_else(|| refused(InvoiceChangeRefusal::UnknownLine(id)))
}

/// Refuses a fund that does not exist, whose budget is inactive or locked, or that the
/// staff member may not receive into (item 14). The command line, without an actor,
/// needs only an open budget.
fn check_fund(connection: &Connection, actor: Option<i64>, fund: FundId) -> Checked<()> {
    let open = connection
        .query_row(
            "SELECT b.active AND NOT b.locked FROM funds f JOIN budgets b ON b.id = f.budget_id
             WHERE f.id = ?1",
            [fund.0],
            |row| row.get::<_, bool>(0),
        )
        .optional()
        .map_err(storage)?;
    match open {
        None => return Err(refused(InvoiceChangeRefusal::UnknownFund(fund))),
        Some(false) => return Err(refused(InvoiceChangeRefusal::FundClosed)),
        Some(true) => {}
    }
    if let Some(actor) = actor
        && crate::funds::may_receive_into(connection, fund, StaffId(actor)).map_err(storage)?
            != Some(true)
    {
        return Err(refused(InvoiceChangeRefusal::FundNotYours));
    }
    Ok(())
}

/// The receipt's prices (item 13), with a price in another currency converted at that
/// currency's rate.
fn priced(connection: &Connection, receipt: &LineReceipt, line: &Line) -> Checked<Priced> {
    let (typed, foreign) = match receipt.price {
        ReceiptPrice::Local(amount) => (amount, None),
        ReceiptPrice::Foreign { amount, currency } => {
            let rate = foreign_rate(connection, currency)?;
            (invoice_price(amount, rate), Some((amount, currency)))
        }
    };
    let prices = receiving_prices(&Receiving {
        typed,
        estimated: line.estimated,
        tax_rate: receipt.tax_rate,
        quantity: receipt.copies,
        invoice_includes_tax: line.invoice_includes_tax,
        rounding: receipt.rounding,
    });
    // Koha: `invoice_unitprice ||= unitprice`, and an empty currency is the active one.
    let (invoice_price, invoice_currency) = match foreign {
        Some((amount, currency)) => (amount, Some(currency)),
        None => (prices.price, None),
    };
    Ok(Priced {
        typed,
        prices,
        invoice_price,
        invoice_currency,
    })
}

/// The rate of `currency`, refused unless it is a currency of the registry, offered, and
/// worth other than 1 (item 13).
fn foreign_rate(connection: &Connection, currency: CurrencyCode) -> Checked<ExchangeRate> {
    let rate = connection
        .query_row(
            "SELECT rate FROM currencies WHERE code = ?1 AND state = 'offered'",
            [currency.as_str()],
            |row| row.get::<_, i64>(0),
        )
        .optional()
        .map_err(storage)?
        .and_then(|rate| ExchangeRate::from_scaled(rate).ok())
        .filter(|rate| *rate != ExchangeRate::ONE);
    rate.ok_or_else(|| refused(InvoiceChangeRefusal::NotForeign))
}

/// Receives the line itself: every copy it still orders came (item 12).
fn in_full(connection: &Connection, receipt: &LineReceipt, priced: &Priced) -> Checked<()> {
    let kept = &priced.prices;
    connection
        .execute(
            "UPDATE order_lines SET received = ?2, status = 'complete', fund_id = ?3, unit = ?4,
                 unit_tax_included = ?5, unit_tax_excluded = ?6, replacement = ?7, note = ?8,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                receipt.line.0,
                receipt.copies,
                receipt.fund.0,
                kept.price.millionths(),
                kept.unit.included.millionths(),
                kept.unit.excluded.millionths(),
                receipt.replacement.millionths(),
                receipt.note.trim(),
            ],
        )
        .map_err(storage)?;
    keep_receipt(connection, receipt.line, receipt, priced)
}

/// Splits the line: it keeps the `left` copies still awaited, and a new line of
/// `quantity` copies, split from it, takes the copies received (items 12 and 15).
fn split(
    connection: &Connection,
    receipt: &LineReceipt,
    line: &Line,
    priced: &Priced,
    (left, quantity): (u16, u16),
) -> Checked<LineId> {
    let rounding = receipt.rounding;
    let ordering_tax = |copies: u16| {
        ordering_tax_value(
            line.estimated.excluded,
            line.ordering_rate,
            copies,
            rounding,
        )
    };
    connection
        .execute(
            "UPDATE order_lines SET quantity = ?2, status = 'partial', tax_value = ?3, note = ?4,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![
                receipt.line.0,
                left,
                ordering_tax(left).millionths(),
                receipt.note.trim(),
            ],
        )
        .map_err(storage)?;
    // The line keeps its own tax rate on receiving, which it has only after a receipt
    // was undone, and so its tax value on receiving (Koha's SQL multiplies by NULL).
    let kept_tax = line.receiving_rate.map(|rate| {
        (
            rate,
            receiving_tax_value(line.unit_excluded, rate, left, rounding),
        )
    });
    keep_awaited(connection, receipt.line, kept_tax, priced)?;
    let kept = &priced.prices;
    connection
        .execute(
            concat!(
                "INSERT INTO order_lines (id, basket_id, instance_id, deleted_instance_id, fund_id,
                 quantity, received, currency, rate, list_includes_tax, list_price, discount,
                 tax_rate, typed_replacement, typed_unit, retail, replacement, estimated, unit,
                 retail_tax_included, retail_tax_excluded, estimated_tax_included,
                 estimated_tax_excluded, unit_tax_included, unit_tax_excluded, tax_value,
                 uncertain, note, vendor_note, delivery_on, status, creator_id, created_on)
             SELECT ",
                next_id!(order_lines),
                ", basket_id, instance_id, deleted_instance_id, ?2, ?3, ?4, currency, rate,
                 list_includes_tax, list_price, discount, tax_rate, typed_replacement,
                 typed_unit, retail, ?5, estimated, ?6, retail_tax_included,
                 retail_tax_excluded, estimated_tax_included, estimated_tax_excluded, ?7, ?8,
                 ?9, uncertain, ?10, vendor_note, delivery_on, 'complete', creator_id,
                 created_on
             FROM order_lines WHERE id = ?1"
            ),
            params![
                receipt.line.0,
                receipt.fund.0,
                quantity,
                receipt.copies,
                receipt.replacement.millionths(),
                kept.price.millionths(),
                kept.unit.included.millionths(),
                kept.unit.excluded.millionths(),
                // Koha computes it for the copies received, before `store` sets a
                // standing line's quantity to 1.
                ordering_tax(receipt.copies).millionths(),
                receipt.note.trim(),
            ],
        )
        .map_err(storage)?;
    let child = LineId(connection.last_insert_rowid());
    connection
        .execute(
            "INSERT INTO order_line_receipts (line_id, parent_id) VALUES (?1, ?2)",
            params![child.0, receipt.line.0],
        )
        .map_err(storage)?;
    // What the vendor calls the line is of both (docs/specs/acquisitions/edifact.md, item 66).
    connection
        .execute(
            "INSERT INTO order_line_vendor_refs (line_id, qualifier, number, product)
             SELECT ?1, qualifier, number, product FROM order_line_vendor_refs
             WHERE line_id = ?2",
            params![child.0, receipt.line.0],
        )
        .map_err(storage)?;
    keep_receipt(connection, child, receipt, priced)?;
    Ok(child)
}

/// The fields of the Items a receipt makes.
#[derive(Clone, Copy)]
enum Made<'a> {
    /// The same for every copy.
    Same(&'a LineCopies),
    /// Each its own (edifact.md, item 74).
    Each(&'a [LineCopies]),
}

/// The fields of the Items a receipt makes (item 17): `made`'s copies when the line's
/// basket, or else the library, makes Items on receiving and the line pays for no
/// subscription (Koha's receipt form hides the Items for one). Fields given when it does
/// not, or none when it does, are refused; [`OrderItems::Unchecked`] makes none.
fn made_now<'a>(line: &Line, made: &'a OrderItems) -> Checked<Option<Made<'a>>> {
    let (library, copies) = match made {
        OrderItems::Unchecked => return Ok(None),
        OrderItems::Checked { library, copies } => (*library, copies.as_ref().map(Made::Same)),
        OrderItems::Each { library, copies } => {
            let some = (!copies.is_empty()).then_some(copies.as_slice());
            (*library, some.map(Made::Each))
        }
        // A file's copies come only with the line ordered.
        OrderItems::File { .. } => {
            return Err(refused(InvoiceChangeRefusal::Items(ItemsRefusal::NotNow)));
        }
    };
    match (
        !line.subscription && line.items_made.unwrap_or(library) == ItemsMade::Receiving,
        copies,
    ) {
        (true, Some(copies)) => Ok(Some(copies)),
        (true, None) => Err(refused(InvoiceChangeRefusal::Items(ItemsRefusal::Missing))),
        (false, Some(_)) => Err(refused(InvoiceChangeRefusal::Items(ItemsRefusal::NotNow))),
        (false, None) => Ok(None),
    }
}

/// The branches of the copies received (item 17a): those of the Items ticked, those said,
/// with the branch of the Items made for the others, or else the first ones of the plan.
fn branches_that_came(
    connection: &Connection,
    receipt: &LineReceipt,
    made: Option<Made<'_>>,
    ticked: &BTreeSet<ItemId>,
) -> Checked<Distribution> {
    if !ticked.is_empty() {
        return order_line_branches::of_items(connection, receipt.line, Some(ticked))
            .map_err(items_refused);
    }
    let shares = |refusal| refused(InvoiceChangeRefusal::Items(ItemsRefusal::Shares(refusal)));
    let said = match &receipt.branches {
        Some(said) => Distribution::new(said, receipt.copies).map_err(shares)?,
        None if made.is_some() => Distribution::default(),
        None => order_line_branches::plan(connection, receipt.line)
            .map_err(items_refused)?
            .first(receipt.copies),
    };
    let Some(made) = made else {
        return Ok(said);
    };
    let made = match made {
        Made::Same(made) => made,
        Made::Each(each) => {
            return Ok(each.iter().fold(Distribution::default(), |all, copy| {
                all.with(&Distribution::of_one(copy.fields.home_branch))
            }));
        }
    };
    let others = BranchCopies {
        branch: made.fields.home_branch,
        copies: receipt.copies.saturating_sub(said.shared()),
    };
    let others = Distribution::new(&[others], receipt.copies).map_err(shares)?;
    Ok(said.with(&others))
}

/// Leaves the line received in part with the branches still to come, and gives the one
/// split from it, of `quantity` copies, those that `came`; a line never shared out stays so.
fn share_out(
    connection: &Connection,
    (awaited, left): (LineId, u16),
    (received, quantity): (LineId, u16),
    came: &Distribution,
) -> Checked<()> {
    let plan = order_line_branches::plan(connection, awaited).map_err(items_refused)?;
    if plan.is_empty() {
        return Ok(());
    }
    order_line_branches::write(connection, awaited, &plan.after(came, left))
        .and_then(|()| order_line_branches::write(connection, received, &came.first(quantity)))
        .map_err(items_refused)
}

/// The Items' refusal, as the receipt's.
pub(crate) fn items_refused(failed: CommandFailed<WriteRefusal>) -> CommandFailed<WriteRefusal> {
    match failed {
        CommandFailed::Rejected(WriteRefusal::OrderLines(LineChangeRefusal::Items(refusal))) => {
            refused(InvoiceChangeRefusal::Items(refusal))
        }
        other => other,
    }
}

/// The suggestion `line` was ordered for, or the line it was split from, with its
/// status (item 18).
pub(crate) fn linked_suggestion(
    connection: &Connection,
    line: LineId,
) -> rusqlite::Result<Option<(SuggestionId, SuggestionStatus)>> {
    let found: Option<(i64, String)> = connection
        .query_row(
            "SELECT s.id, s.status FROM order_line_suggestions l
             JOIN suggestions s ON s.id = l.suggestion_id
             WHERE l.line_id = ?1
                OR l.line_id = (SELECT parent_id FROM order_line_receipts WHERE line_id = ?1)
             ORDER BY l.line_id = ?1 DESC LIMIT 1",
            [line.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    found
        .map(|(id, status)| {
            SuggestionStatus::from_name(&status)
                .map(|status| (SuggestionId(id), status))
                .ok_or_else(|| conversion(1, &status))
        })
        .transpose()
}

/// Sets to available the suggestion line `line` was ordered for, with the reason given,
/// and the other accepted or ordered suggestions of the same book ([`same_book`]), and
/// settles each reader's hold and notice, whoever suggested first before the others; one
/// already available stays as it is (items 18 and 18a). Answers the holds placed.
///
/// Koha: `ModReceiveOrder` sets one suggestion of the same record available, whatever its
/// status (deviation, item 18). `finishreceive.pl` then gives it the reason.
fn make_available(
    tx: &WriteTx<'_>,
    line: LineId,
    instance: Option<InstanceId>,
    received: &SuggestionReceived,
) -> Checked<Vec<HoldId>> {
    let connection = tx.connection();
    let linked = linked_suggestion(connection, line).map_err(storage)?;
    let mut found = match instance {
        Some(instance) => same_book(connection, instance).map_err(storage)?,
        None => Vec::new(),
    };
    if let Some((id, status)) = linked
        && !found.iter().any(|(other, _)| *other == id)
    {
        found.push((id, status));
    }
    let reason = received
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty());
    let mut holds = Vec::new();
    for row in found {
        // The reason typed on the receipt answers the reader of this line alone.
        let own = linked.is_some_and(|(id, _)| id == row.0);
        if let Some(instance) = instance {
            connection
                .execute(
                    "UPDATE suggestions SET instance_id = ?2
                     WHERE id = ?1 AND instance_id IS NULL",
                    params![row.0.0, instance.0],
                )
                .map_err(storage)?;
        }
        let change = (SuggestionStatus::Available, reason.filter(|_| own), None);
        holds.extend(set_status(tx, &[row], change, &received.at)?);
    }
    Ok(holds)
}

/// The accepted and ordered suggestions of the book `instance` describes, the oldest
/// first: those that name the record, and those that name none and give one of its ISBNs
/// (item 18a). A title alone never matches: another edition may have the same one.
fn same_book(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<Vec<(SuggestionId, SuggestionStatus)>> {
    let isbns: BTreeSet<String> = connection
        .prepare_cached(
            "SELECT value FROM instance_identifiers WHERE instance_id = ?1 AND kind = ?2",
        )?
        .query_map(
            params![instance.0, i64::from(IdentifierKind::Isbn.code())],
            |row| row.get::<_, String>(0),
        )?
        .filter_map(|value| value.map(|value| isbn13(&value)).transpose())
        .collect::<rusqlite::Result<_>>()?;
    let mut statement = connection.prepare_cached(
        "SELECT id, status, isbn, instance_id FROM suggestions
         WHERE status IN ('accepted', 'ordered')
           AND (instance_id = ?1 OR (instance_id IS NULL AND isbn IS NOT NULL))
         ORDER BY suggested_on, id",
    )?;
    let mut rows = statement.query([instance.0])?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let named = row.get::<_, Option<i64>>(3)?.is_some();
        let isbn = row.get::<_, Option<String>>(2)?;
        if named
            || isbn
                .as_deref()
                .and_then(isbn13)
                .is_some_and(|isbn| isbns.contains(&isbn))
        {
            let status: String = row.get(1)?;
            let status =
                SuggestionStatus::from_name(&status).ok_or_else(|| conversion(1, &status))?;
            found.push((SuggestionId(row.get(0)?), status));
        }
    }
    Ok(found)
}

/// The Items of `line` still on order, by Item (item 16).
pub(crate) fn items_on_order(
    connection: &Connection,
    line: LineId,
) -> rusqlite::Result<Vec<ItemId>> {
    connection
        .prepare_cached("SELECT item_id FROM order_line_items WHERE line_id = ?1 ORDER BY item_id")?
        .query_map([line.0], |row| Ok(ItemId(row.get(0)?)))?
        .collect()
}

/// Gives the Items of the received line `received` what the receipt says (item 16): the
/// `ticked` ones move to it when the receipt split the line, every one of its Items takes
/// the unit price as typed and the replacement price, both rounded to the cent, and the
/// day received as its acquisition and last seen day, and the ticked ones take the
/// library's status on receiving.
///
/// Koha: `ModReceiveOrder` (`ModItemOrder`), `finishreceive.pl`
/// (`AcqItemSetSubfieldsWhenReceived` on the Items received, then the prices and days on
/// every Item of the received line).
fn receive_items(
    tx: &WriteTx<'_>,
    receipt: &LineReceipt,
    priced: &Priced,
    received: LineId,
    ticked: &BTreeSet<ItemId>,
) -> Checked<()> {
    let connection = tx.connection();
    let mut status = connection
        .prepare_cached(
            "UPDATE items SET not_for_loan = ?2, row_version = row_version + 1 WHERE id = ?1",
        )
        .map_err(storage)?;
    let mut moved = connection
        .prepare_cached("UPDATE order_line_items SET line_id = ?2 WHERE item_id = ?1")
        .map_err(storage)?;
    for item in ticked {
        let current: i64 = connection
            .query_row(
                "SELECT not_for_loan FROM items WHERE id = ?1",
                [item.0],
                |row| row.get(0),
            )
            .map_err(storage)?;
        status
            .execute(params![
                item.0,
                receipt.item_status.status_after(current, ON_ORDER)
            ])
            .map_err(storage)?;
        moved
            .execute(params![item.0, received.0])
            .map_err(storage)?;
    }
    let day = receipt.received_on.to_string();
    connection
        .execute(
            "UPDATE items SET price_cents = ?2, replacement_price_cents = ?3, acquired_on = ?4,
                 last_seen = ?4, replacement_price_on = ?4, came_from = coalesce((
                     SELECT v.name FROM order_lines l JOIN baskets b ON b.id = l.basket_id
                     JOIN vendors v ON v.id = b.vendor_id WHERE l.id = ?1), came_from),
                 row_version = row_version + 1
             WHERE id IN (SELECT item_id FROM order_line_items WHERE line_id = ?1)",
            params![
                received.0,
                priced.typed.cents(),
                receipt.replacement.cents(),
                day
            ],
        )
        .map_err(storage)?;
    Ok(())
}

/// Stores the receipt of `line`: its day, invoice, tax rate and value on receiving, and
/// the invoice price, keeping the line it was split from.
fn keep_receipt(
    connection: &Connection,
    line: LineId,
    receipt: &LineReceipt,
    priced: &Priced,
) -> Checked<()> {
    connection
        .execute(
            "INSERT INTO order_line_receipts (line_id, received_on, invoice_id, tax_rate,
                 tax_value, invoice_price, invoice_currency)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (line_id) DO UPDATE SET received_on = excluded.received_on,
                 invoice_id = excluded.invoice_id, tax_rate = excluded.tax_rate,
                 tax_value = excluded.tax_value, invoice_price = excluded.invoice_price,
                 invoice_currency = excluded.invoice_currency",
            params![
                line.0,
                receipt.received_on.to_string(),
                receipt.invoice.0,
                receipt.tax_rate.ten_thousandths(),
                priced.prices.tax_value.millionths(),
                priced.invoice_price.millionths(),
                priced.invoice_currency.map(CurrencyCode::as_str),
            ],
        )
        .map_err(storage)?;
    Ok(())
}

/// Stores what a split leaves the line that keeps the copies still awaited: the invoice
/// price, and its tax value on receiving computed again when it has a tax rate on
/// receiving (Koha: `ModReceiveOrder`).
fn keep_awaited(
    connection: &Connection,
    line: LineId,
    kept_tax: Option<(TaxRate, Amount)>,
    priced: &Priced,
) -> Checked<()> {
    connection
        .execute(
            "INSERT INTO order_line_receipts (line_id, tax_rate, tax_value, invoice_price,
                 invoice_currency)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (line_id) DO UPDATE SET tax_value = excluded.tax_value,
                 invoice_price = excluded.invoice_price,
                 invoice_currency = excluded.invoice_currency",
            params![
                line.0,
                kept_tax.map(|(rate, _)| rate.ten_thousandths()),
                kept_tax.map(|(_, value)| value.millionths()),
                priced.invoice_price.millionths(),
                priced.invoice_currency.map(CurrencyCode::as_str),
            ],
        )
        .map_err(storage)?;
    Ok(())
}

/// How many lines were received into invoice `id` (item 5).
pub(crate) fn lines_of_invoice(connection: &Connection, id: InvoiceId) -> Checked<u32> {
    connection
        .query_row(
            "SELECT count(*) FROM order_line_receipts WHERE invoice_id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)
}

/// Moves the lines received into invoice `from` to invoice `to` (item 5).
pub(crate) fn move_lines(connection: &Connection, from: InvoiceId, to: InvoiceId) -> Checked<()> {
    connection
        .execute(
            "UPDATE order_line_receipts SET invoice_id = ?2 WHERE invoice_id = ?1",
            params![from.0, to.0],
        )
        .map_err(storage)?;
    Ok(())
}

fn conversion(column: usize, error: &impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Integer,
        error.to_string().into(),
    )
}
