// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving by the invoices of vendors (docs/specs/acquisitions/edifact.md, items 69 to
//! 77). As with a quote, one plan serves the page and the writer.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::baskets::BasketId;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::edi::{
    Asks, CopyPrice, EdiKind, EdiMessage, EdiMessageId, EdiOutput, EdiRefusal, InvoiceLineRead,
    InvoiceRead, InvoiceSeen, InvoicedLine, InvoicedOrder, LibraryTerms, LineTrouble, OrdersBy,
    Picked,
};
use elzevir_app::holds::HoldId;
use elzevir_app::invoices::{InvoiceCommand, InvoiceHeader, InvoiceId, InvoiceOutput};
use elzevir_app::order_line_items::{LineCopies, OrderItems};
use elzevir_app::order_lines::{LineId, StoredLine};
use elzevir_app::order_receipts::{LineReceipt, ReceiptPrice, Received, SuggestionReceived};
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::distribution::{BranchCopies, Distribution};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::invoice::{InvoiceDraft, number_key};
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::receipt::Receivable;
use elzevir_domain::catalog::{BranchId, ItemId};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use super::codes::{self, CopyFound, Lacks};
use super::koha::{Numbered, numbered};
use super::response::{applied, to_apply};
use super::{Failed, read, refused, storage};
use crate::cached::CachedStatements;
use crate::order_line_items::taken;
use crate::{CommandFailed, WriteTx};

/// The basket of an order line, as receiving looks at it.
struct Basket {
    vendor: i64,
    standing: bool,
    items_made: Option<ItemsMade>,
    invoice_includes_tax: bool,
}

/// What receiving a line of an invoice takes.
struct Receipt {
    line: StoredLine,
    copies: u16,
    price: CopyPrice,
    includes_tax: bool,
    /// The Items that wait and came, each with the barcode to give it.
    items: Vec<(ItemId, Option<String>)>,
    /// The Items to make now.
    made: Vec<LineCopies>,
    /// The branches of the copies, when every one says its own and the line has no Items.
    branches: Option<Vec<BranchCopies>>,
}

/// A line of an invoice, and what becomes of it.
struct Planned {
    order: Option<InvoicedOrder>,
    receipt: Result<Receipt, LineTrouble>,
    unknown: Vec<String>,
    taken: Vec<String>,
}

/// An invoice, and what becomes of it.
struct Plan {
    invoice: InvoiceRead,
    asks: Asks,
    bad_currency: Option<String>,
    /// The currency of its amounts, when it is not the library's own.
    foreign: Option<CurrencyCode>,
    lines: Vec<Planned>,
}

struct Planner<'a> {
    db: &'a Connection,
    vendor: i64,
    by: OrdersBy,
    picked: &'a Picked,
    terms: &'a LibraryTerms,
    /// The copies that the lines before take of each order line.
    received: BTreeMap<LineId, u16>,
    /// The Items that they take.
    items: BTreeSet<ItemId>,
    /// The barcodes that they give.
    barcodes: BTreeSet<String>,
    asks: Asks,
}

/// Why an order line that stands so is not received, whatever the invoice says.
const fn not_receivable(status: LineStatus, standing: bool) -> Option<LineTrouble> {
    match status {
        LineStatus::Cancelled => Some(LineTrouble::Cancelled),
        LineStatus::Complete => Some(LineTrouble::Received),
        LineStatus::New if !standing => Some(LineTrouble::NotOrdered),
        LineStatus::New | LineStatus::Ordered | LineStatus::PartlyReceived => None,
    }
}

impl Planner<'_> {
    fn basket(&self, basket: BasketId) -> rusqlite::Result<Basket> {
        self.db.query_row_cached(
            "SELECT b.vendor_id, b.standing, b.items_made, coalesce(p.invoice_includes_tax, 1)
             FROM baskets b LEFT JOIN vendor_purchasing p ON p.vendor_id = b.vendor_id
             WHERE b.id = ?1",
            [basket.0],
            |row| {
                let made: Option<String> = row.get(2)?;
                Ok(Basket {
                    vendor: row.get(0)?,
                    standing: row.get(1)?,
                    items_made: made.as_deref().and_then(ItemsMade::from_name),
                    invoice_includes_tax: row.get(3)?,
                })
            },
        )
    }

    /// What becomes of `line` (items 71 to 74).
    fn line(&mut self, line: &InvoiceLineRead) -> rusqlite::Result<Planned> {
        let mut planned = Planned {
            order: None,
            receipt: Err(LineTrouble::NoOrderLine),
            unknown: Vec::new(),
            taken: Vec::new(),
        };
        let named = match line.order_line {
            Some(number) => numbered(self.db, number, self.vendor)?,
            None => Numbered::Nowhere,
        };
        let stored = match named {
            Numbered::Line(id) => crate::order_lines::read_line(self.db, id)?,
            Numbered::Nowhere => None,
            Numbered::Two => {
                planned.receipt = Err(LineTrouble::TwoOrderLines);
                return Ok(planned);
            }
        };
        let Some(stored) = stored else {
            return Ok(planned);
        };
        let basket = self.basket(stored.basket)?;
        if basket.vendor != self.vendor {
            planned.receipt = Err(LineTrouble::OtherVendor);
            return Ok(planned);
        }
        let receivable = Receivable {
            status: stored.status,
            quantity: stored.terms.quantity,
            received: stored.received,
            standing: basket.standing,
        };
        let before = self.received.get(&stored.id).copied().unwrap_or_default();
        let waiting = if receivable.awaits() {
            receivable.most_copies().saturating_sub(before)
        } else {
            0
        };
        planned.order = Some(InvoicedOrder {
            line: stored.id,
            title: stored.title.clone(),
            basket: stored.basket,
            waiting,
        });
        let trouble = not_receivable(stored.status, basket.standing);
        let (copies, price) = match trouble.map_or_else(|| billed(line, waiting), Err) {
            Ok(billed) => billed,
            Err(trouble) => {
                planned.receipt = Err(trouble);
                return Ok(planned);
            }
        };
        let mut found = Vec::with_capacity(copies.len());
        for asked in copies {
            let copy = CopyFound::of(self.db, asked, self.by, self.picked.branch)?;
            planned.unknown.extend(copy.unknown.iter().cloned());
            found.push((asked, copy));
        }
        planned.unknown.sort();
        planned.unknown.dedup();
        let barcodes = self.barcodes(&found, &mut planned.taken)?;
        let items = self.items(stored.id, &found, &barcodes)?;
        let made = basket.items_made.unwrap_or(self.terms.items_made);
        let makes = made == ItemsMade::Receiving && stored.subscription.is_none();
        let mut new = Vec::new();
        if makes {
            for ((asked, copy), barcode) in found.iter().zip(barcodes) {
                let (branch, policy) = copy.lacks();
                self.asks.branch |= branch;
                self.asks.policy |= policy;
                match copy.item(self.picked, self.terms, barcode) {
                    Ok(item) => new.push(item),
                    Err(lacks) => {
                        planned.receipt = Err(match lacks {
                            Lacks::Branch => LineTrouble::NoBranch(asked.branch.clone()),
                            Lacks::Policy => LineTrouble::NoPolicy(asked.kind.clone()),
                        });
                        return Ok(planned);
                    }
                }
            }
        }
        *self.received.entry(stored.id).or_default() += line.quantity;
        self.items.extend(items.iter().map(|(item, _)| *item));
        let branches = (items.is_empty() && !makes)
            .then(|| shares(found.iter().map(|(_, copy)| copy.branch)))
            .flatten();
        planned.receipt = Ok(Receipt {
            line: stored,
            copies: line.quantity,
            price,
            includes_tax: basket.invoice_includes_tax,
            items,
            made: new,
            branches,
        });
        Ok(planned)
    }

    /// The barcode of each copy, without those that another Item has, which are `told`.
    fn barcodes(
        &mut self,
        copies: &[(&elzevir_app::edi::CopyAsked, CopyFound)],
        told: &mut Vec<String>,
    ) -> rusqlite::Result<Vec<Option<String>>> {
        let mut barcodes = Vec::with_capacity(copies.len());
        for (_, copy) in copies {
            let barcode = match &copy.barcode {
                Some(written) => {
                    let read = crate::policy::scanned_barcode(self.db, written)?.into_owned();
                    if taken(self.db, &read)? || !self.barcodes.insert(read.to_lowercase()) {
                        told.push(read);
                        None
                    } else {
                        Some(read)
                    }
                }
                None => None,
            };
            barcodes.push(barcode);
        }
        Ok(barcodes)
    }

    /// The Items of `line` that wait and came: for each copy, one of its branch, or else the
    /// first of those left (item 74).
    fn items(
        &self,
        line: LineId,
        copies: &[(&elzevir_app::edi::CopyAsked, CopyFound)],
        barcodes: &[Option<String>],
    ) -> rusqlite::Result<Vec<(ItemId, Option<String>)>> {
        let mut waiting: Vec<(ItemId, BranchId, bool)> = self
            .db
            .prepare_cached(
                "SELECT i.id, i.home_branch, i.barcode IS NULL
                 FROM order_line_items l JOIN items i ON i.id = l.item_id
                 WHERE l.line_id = ?1 ORDER BY i.id",
            )?
            .query_map([line.0], |row| {
                Ok((ItemId(row.get(0)?), BranchId(row.get(1)?), row.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        waiting.retain(|(item, ..)| !self.items.contains(item));
        let mut came: Vec<Option<(ItemId, Option<String>)>> = vec![None; copies.len()];
        for of_branch in [true, false] {
            for ((place, (_, copy)), barcode) in came.iter_mut().zip(copies).zip(barcodes) {
                if place.is_some() {
                    continue;
                }
                let at = if of_branch {
                    (waiting.iter()).position(|(_, branch, _)| Some(*branch) == copy.branch)
                } else {
                    (!waiting.is_empty()).then_some(0)
                };
                if let Some(at) = at {
                    let (item, _, bare) = waiting.remove(at);
                    *place = Some((item, barcode.clone().filter(|_| bare)));
                }
            }
        }
        Ok(came.into_iter().flatten().collect())
    }
}

/// The copies of a line and the price of one, or why they cannot be received when `waiting`
/// are.
fn billed(
    line: &InvoiceLineRead,
    waiting: u16,
) -> Result<(&[elzevir_app::edi::CopyAsked], CopyPrice), LineTrouble> {
    match (line.quantity, &line.copies, line.price) {
        (0, ..) => Err(LineTrouble::BadQuantity(0)),
        (invoiced, ..) if invoiced > waiting => Err(LineTrouble::TooMany { invoiced, waiting }),
        (_, Err(described), _) => Err(LineTrouble::CopiesDiffer {
            said: line.quantity,
            described: *described,
        }),
        (_, Ok(_), None) => Err(LineTrouble::NoPrice),
        (_, Ok(copies), Some(price)) => Ok((copies, price)),
    }
}

/// The branches of copies that all say one.
fn shares(branches: impl Iterator<Item = Option<BranchId>>) -> Option<Vec<BranchCopies>> {
    let all = branches.map(|branch| branch.map(Distribution::of_one));
    let sum = all.reduce(|sum, one| Some(sum?.with(&one?)))??;
    Some(sum.shares().to_vec())
}

/// What becomes of the invoice `message`; `None` when its file no longer reads.
fn plan(
    db: &Connection,
    message: &EdiMessage,
    (picked, terms): (&Picked, &LibraryTerms),
) -> rusqlite::Result<Option<Plan>> {
    let file = read::file(db, message.id)?;
    let Some(invoice) = file.and_then(|file| InvoiceRead::of(&file.bytes, file.at)) else {
        return Ok(None);
    };
    let own = if invoice.currency.is_empty() {
        Some(true)
    } else {
        codes::currency(db, &invoice.currency)?
    };
    let mut planner = Planner {
        db,
        vendor: message.vendor.0,
        by: super::orders::by_of(db, message.connection)?,
        picked,
        terms,
        received: BTreeMap::new(),
        items: BTreeSet::new(),
        barcodes: BTreeSet::new(),
        asks: Asks::default(),
    };
    let lines = (invoice.lines.iter())
        .map(|line| planner.line(line))
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(Plan {
        asks: planner.asks,
        bad_currency: own.is_none().then(|| invoice.currency.clone()),
        foreign: (own == Some(false))
            .then(|| CurrencyCode::parse(&invoice.currency).ok())
            .flatten(),
        invoice,
        lines,
    }))
}

/// What applying an invoice does, for its page; `None` for another kind of message.
pub(super) fn seen(
    db: &Connection,
    id: EdiMessageId,
    settled: (&Picked, &LibraryTerms),
) -> rusqlite::Result<Option<InvoiceSeen>> {
    let Some(message) = read::message(db, id)?.filter(|one| one.kind == EdiKind::Invoice) else {
        return Ok(None);
    };
    let Some(plan) = plan(db, &message, settled)? else {
        return Ok(None);
    };
    let namesake = db
        .query_row_cached(
            "SELECT id FROM invoices WHERE vendor_id = ?1 AND number_key = ?2
             ORDER BY id LIMIT 1",
            params![message.vendor.0, number_key(&plan.invoice.number)],
            |row| row.get(0).map(InvoiceId),
        )
        .optional()?;
    Ok(Some(InvoiceSeen {
        counts: plan.invoice.counts,
        day: plan.invoice.day,
        asks: plan.asks,
        namesake,
        bad_currency: plan.bad_currency,
        lines: (plan.lines.into_iter())
            .map(|line| InvoicedLine {
                order: line.order,
                trouble: line.receipt.err(),
                unknown: line.unknown,
                taken_barcodes: line.taken,
            })
            .collect(),
    }))
}

/// What receiving did, line by line.
#[derive(Default)]
struct Done {
    lines: Vec<LineId>,
    copies: usize,
    items: Vec<ItemId>,
    holds: Vec<HoldId>,
}

/// Makes the invoice and receives its lines (items 69 to 77), whole or not at all.
///
/// Koha: `Koha::EDI::process_invoice`, `receipt_items`
pub(super) fn receive(
    tx: &WriteTx<'_>,
    read: (EdiMessageId, i64),
    (picked, received_on): (&Picked, Date),
    terms: &LibraryTerms,
) -> Result<EdiOutput, Failed> {
    let db = tx.connection();
    let message = to_apply(db, read, EdiKind::Invoice)?;
    let plan = (plan(db, &message, (picked, terms)).map_err(storage)?)
        .filter(|plan| plan.invoice.counts)
        .ok_or_else(|| refused(EdiRefusal::NotAnInvoice))?;
    if let Some(code) = plan.bad_currency {
        return Err(refused(EdiRefusal::CurrencyNotOffered(code)));
    }
    if (picked.lines.last()).is_none_or(|last| *last >= plan.lines.len()) {
        return Err(refused(EdiRefusal::NothingToApply));
    }
    let invoice = new_invoice(tx, &message, &plan.invoice)?;
    let mut done = Done::default();
    for (at, (line, read)) in (plan.lines.into_iter().zip(&plan.invoice.lines).enumerate())
        .filter(|(at, _)| picked.lines.contains(at))
    {
        let receipt = (line.receipt)
            .map_err(|trouble| refused(EdiRefusal::LineInTrouble(at + 1, trouble)))?;
        let came = Came {
            invoice,
            received_on,
            foreign: plan.foreign,
            rate: read.tax_rate,
        };
        receive_line(tx, at, receipt, &came, terms, &mut done)?;
    }
    applied(db, message.id).map_err(storage)?;
    db.execute_cached(
        "INSERT INTO edi_outcomes (message_id, invoice_id) VALUES (?1, ?2)",
        params![message.id.0, invoice.0],
    )
    .map_err(storage)?;
    Ok(EdiOutput::InvoiceMade {
        message: message.id,
        invoice,
        lines: done.lines,
        copies: done.copies,
        items: done.items,
        holds: done.holds,
    })
}

/// The invoice in Acquisitions (item 70).
fn new_invoice(
    tx: &WriteTx<'_>,
    message: &EdiMessage,
    invoice: &InvoiceRead,
) -> Result<InvoiceId, Failed> {
    let db = tx.connection();
    let fund: Option<i64> = db
        .query_row_cached(
            "SELECT delivery_fund_id FROM edi_connections WHERE id = ?1",
            [message.connection.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    // A delivery that costs nothing is charged to no fund.
    let delivery = invoice.delivery.filter(|amount| amount.millionths() > 0);
    let command = InvoiceCommand::Add {
        vendor: message.vendor,
        header: InvoiceHeader {
            invoice: InvoiceDraft {
                number: invoice.number.clone(),
                shipped_on: invoice.day,
                billed_on: invoice.tax_day,
                shipping: delivery,
            },
            shipping_fund: fund.map(FundId).filter(|_| delivery.is_some()),
        },
    };
    match crate::invoices::apply(tx, &command) {
        Ok(WriteOutput::Invoices(InvoiceOutput::Saved { id, .. })) => Ok(id),
        Ok(_) => Err(refused(EdiRefusal::NotAnInvoice)),
        Err(CommandFailed::Rejected(WriteRefusal::Invoices(why))) => {
            Err(refused(EdiRefusal::Invoice(why)))
        }
        Err(other) => Err(other),
    }
}

/// What every line of an invoice shares, and the tax rate of this one.
struct Came {
    invoice: InvoiceId,
    received_on: Date,
    foreign: Option<CurrencyCode>,
    rate: Option<elzevir_domain::acquisitions::rate::TaxRate>,
}

/// Receives the line `at` of the message (items 71 to 75).
fn receive_line(
    tx: &WriteTx<'_>,
    at: usize,
    receipt: Receipt,
    came: &Came,
    terms: &LibraryTerms,
    done: &mut Done,
) -> Result<(), Failed> {
    let db = tx.connection();
    for (item, barcode) in &receipt.items {
        let Some(barcode) = barcode else { continue };
        db.execute_cached(
            "UPDATE items SET barcode = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![item.0, barcode],
        )
        .map_err(storage)?;
    }
    let amount = if receipt.includes_tax {
        receipt.price.with_tax
    } else {
        receipt.price.without
    };
    // A line before may have received a part of the same order line.
    let version = db
        .query_row_cached(
            "SELECT row_version FROM order_lines WHERE id = ?1",
            [receipt.line.id.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    let items: Vec<ItemId> = receipt.items.iter().map(|(item, _)| *item).collect();
    let command = InvoiceCommand::Receive(Box::new(LineReceipt {
        line: receipt.line.id,
        line_version: version,
        invoice: came.invoice,
        invoice_version: 1,
        copies: receipt.copies,
        received_on: came.received_on,
        today: Some(terms.today),
        early: false,
        fund: receipt.line.fund,
        price: match came.foreign {
            Some(currency) => ReceiptPrice::Foreign { amount, currency },
            None => ReceiptPrice::Local(amount),
        },
        tax_rate: came.rate.unwrap_or(receipt.line.terms.tax_rate),
        replacement: receipt.line.prices.form.replacement,
        note: receipt.line.terms.note,
        rounding: terms.rounding,
        items: items.clone(),
        item_status: terms.item_status,
        made: OrderItems::Each {
            library: terms.items_made,
            copies: receipt.made,
        },
        branches: receipt.branches,
        suggestion: Some(SuggestionReceived {
            reason: None,
            at: tx.at()?,
        }),
    }));
    match crate::invoices::apply(tx, &command) {
        Ok(WriteOutput::Invoices(InvoiceOutput::Received(Received { line, split, holds }))) => {
            done.lines.push(line.0);
            done.lines.extend(split);
            done.copies += usize::from(receipt.copies);
            done.items.extend(items);
            done.holds.extend(holds);
            Ok(())
        }
        Ok(_) => Err(refused(EdiRefusal::NotAnInvoice)),
        Err(CommandFailed::Rejected(WriteRefusal::Invoices(why))) => {
            Err(refused(EdiRefusal::Receipt(at + 1, why)))
        }
        Err(other) => Err(other),
    }
}
