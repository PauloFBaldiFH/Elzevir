// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's invoices (`aqinvoices`) and their adjustments (`aqinvoice_adjustments`) for the
//! switch, fitted to the rules of items 1 and 6 (docs/specs/acquisitions/receiving.md,
//! item 21). The vendors and funds they name are found by the writer, through the keys
//! the earlier steps of the switch kept.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::adjustment::{
    Adjustment, AdjustmentRefusal, MAX_ADJUSTMENT_NOTE, MAX_ADJUSTMENT_REASON, reason_name,
};
use elzevir_domain::acquisitions::amount::{Amount, MAX_AMOUNT};
use elzevir_domain::acquisitions::invoice::{Invoice, InvoiceDraft, MAX_INVOICE_NUMBER};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::budgets::millionths;
use super::dump::{Row, Table};
use super::{KohaPlan, date, number, text};

/// The authorised values naming an adjustment's reason (Koha: `ADJ_REASON`).
const ADJUSTMENT_REASON: &str = "ADJ_REASON";

/// A row of `aqinvoices`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaInvoiceRow {
    /// `invoiceid`, Koha's key.
    pub id: u64,
    /// `invoicenumber`.
    pub number: Option<String>,
    /// `booksellerid`, its vendor.
    pub vendor: Option<u64>,
    /// `shipmentdate`.
    pub shipped_on: Option<Date>,
    /// `billingdate`.
    pub billed_on: Option<Date>,
    /// `closedate`; none while open.
    pub closed_on: Option<Date>,
    /// `shipmentcost`, as Koha wrote it.
    pub shipping: Option<String>,
    /// `shipmentcost_budgetid`, the shipping cost's fund.
    pub shipping_fund: Option<u64>,
    /// Whether `message_id` names an EDIFACT message.
    pub message: bool,
}

/// A row of `aqinvoice_adjustments`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaAdjustmentRow {
    /// `adjustment_id`, Koha's key.
    pub id: u64,
    /// `invoiceid`.
    pub invoice: u64,
    /// `adjustment`, as Koha wrote it.
    pub amount: Option<String>,
    /// `reason`, an `ADJ_REASON` code.
    pub reason: Option<String>,
    /// `note`.
    pub note: Option<String>,
    /// `budget_id`, its fund.
    pub fund: Option<u64>,
    /// `encumber_open`.
    pub encumber_open: bool,
}

/// The invoice rows of a dump, by Koha number, and the reasons their adjustments name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaInvoiceRows {
    /// The rows of `aqinvoices`.
    pub invoices: Vec<KohaInvoiceRow>,
    /// The rows of `aqinvoice_adjustments`.
    pub adjustments: Vec<KohaAdjustmentRow>,
    /// The `ADJ_REASON` values: code to description.
    pub reasons: BTreeMap<String, String>,
    /// The receipt columns of `aqorders`, for the lines that have any.
    pub receipts: Vec<KohaReceiptRow>,
}

/// A Koha adjustment, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaInvoiceAdjustment {
    /// Koha's `adjustment_id`, kept in `koha_keys`.
    pub koha_id: u64,
    /// The adjustment, its reason named by the `ADJ_REASON` description.
    pub adjustment: Adjustment,
    /// Koha's number of its fund, found by the writer; none without one.
    pub fund: Option<u64>,
}

/// A Koha invoice with its adjustments, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaInvoice {
    /// Koha's `invoiceid`, kept in `koha_keys`.
    pub koha_id: u64,
    /// Koha's number of its vendor, found by the writer.
    pub vendor: u64,
    /// Its header, fitted to item 1.
    pub invoice: Invoice,
    /// The day it was closed; none while open.
    pub closed_on: Option<Date>,
    /// Koha's number of the shipping cost's fund, found by the writer.
    pub shipping_fund: Option<u64>,
    /// Its adjustments, by Koha number.
    pub adjustments: Vec<KohaInvoiceAdjustment>,
}

/// The invoices of one switch and the library's list of reasons.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaInvoicesBatch {
    /// The `ADJ_REASON` descriptions, the list of item 7, in Koha's order of codes.
    pub reasons: Vec<String>,
    /// The invoices, by Koha number.
    pub invoices: Vec<KohaInvoice>,
}

/// Why a Koha invoice or adjustment does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InvoiceLeftOut {
    /// The invoice names no vendor.
    NoVendor,
    /// The adjustment's invoice is not in the dump or does not come.
    NoInvoice,
    /// The adjustment's amount is unreadable or beyond what an amount may hold.
    BadAmount,
    /// The adjustment has neither an amount nor a reason.
    Empty,
    /// A field the Elzevir cannot keep even after the fittings of item 21.
    Unreadable,
}

/// What reading the invoices fitted or left out, by count (item 21).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InvoicesRead {
    /// Invoices that do not come, by Koha number.
    pub invoices_left: Vec<(u64, InvoiceLeftOut)>,
    /// Adjustments that do not come, by Koha number.
    pub adjustments_left: Vec<(u64, InvoiceLeftOut)>,
    /// Invoices without a number, numbered with Koha's.
    pub numbers_given: usize,
    /// Numbers cut to 100 characters, their control characters made spaces.
    pub numbers_cut: usize,
    /// Shipping costs that are negative or unreadable, which come as none.
    pub shipping_dropped: usize,
    /// Invoices with an EDIFACT message, counted and not kept.
    pub messages: usize,
    /// Reasons cut to 100 characters, or named by their code.
    pub reasons_fitted: usize,
    /// Notes cut to 2,000 characters.
    pub notes_cut: usize,
}

/// Reads `aqinvoices`, `aqinvoice_adjustments` and the `ADJ_REASON` values into the plan.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    super::invoice_files::read(tables, plan);
    super::purchase_fields::read(tables, plan);
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let read = &mut plan.invoices;
    read.invoices = rows(Table::Invoices)
        .iter()
        .filter_map(|row| {
            Some(KohaInvoiceRow {
                id: number(text(row, "invoiceid").as_deref())?,
                number: text(row, "invoicenumber"),
                vendor: number(text(row, "booksellerid").as_deref()),
                shipped_on: date(text(row, "shipmentdate").as_deref()),
                billed_on: date(text(row, "billingdate").as_deref()),
                closed_on: date(text(row, "closedate").as_deref()),
                shipping: text(row, "shipmentcost"),
                shipping_fund: number(text(row, "shipmentcost_budgetid").as_deref()),
                message: number(text(row, "message_id").as_deref()).is_some(),
            })
        })
        .collect();
    read.invoices.sort_by_key(|row| row.id);
    read.adjustments = rows(Table::InvoiceAdjustments)
        .iter()
        .filter_map(|row| {
            Some(KohaAdjustmentRow {
                id: number(text(row, "adjustment_id").as_deref())?,
                invoice: number(text(row, "invoiceid").as_deref())?,
                amount: text(row, "adjustment"),
                reason: text(row, "reason"),
                note: text(row, "note"),
                fund: number(text(row, "budget_id").as_deref()),
                encumber_open: text(row, "encumber_open").is_none_or(|value| value != "0"),
            })
        })
        .collect();
    read.adjustments.sort_by_key(|row| row.id);
    receipts::read(tables, &mut read.receipts);
    for row in rows(Table::AuthorisedValues) {
        if text(row, "category").as_deref() != Some(ADJUSTMENT_REASON) {
            continue;
        }
        if let Some(code) = text(row, "authorised_value") {
            let description = text(row, "lib").unwrap_or_else(|| code.clone());
            read.reasons.insert(code, description);
        }
    }
}

impl KohaPlan {
    /// The invoices and their adjustments, fitted (item 21).
    #[must_use]
    pub fn invoices_batch(&self) -> (KohaInvoicesBatch, InvoicesRead) {
        let rows = &self.invoices;
        let mut read = InvoicesRead::default();
        let mut reasons = Vec::new();
        let mut named = BTreeSet::new();
        for description in rows.reasons.values() {
            // Cut as an adjustment's reason is, so each adjustment names one on the list;
            // the adjustments count the cuts.
            let name = fitted(description, MAX_ADJUSTMENT_REASON, &mut 0);
            if let Some(name) = reason_name(&name)
                && named.insert(name.to_lowercase())
            {
                reasons.push(name);
            }
        }
        let mut invoices = Vec::new();
        for row in &rows.invoices {
            match invoice(row, &mut read) {
                Ok(invoice) => invoices.push(invoice),
                Err(left) => read.invoices_left.push((row.id, left)),
            }
        }
        for row in &rows.adjustments {
            let Ok(at) = invoices.binary_search_by_key(&row.invoice, |invoice| invoice.koha_id)
            else {
                read.adjustments_left
                    .push((row.id, InvoiceLeftOut::NoInvoice));
                continue;
            };
            match adjustment(row, &rows.reasons, &mut read) {
                Ok(adjustment) => {
                    if let Some(invoice) = invoices.get_mut(at) {
                        invoice.adjustments.push(adjustment);
                    }
                }
                Err(left) => read.adjustments_left.push((row.id, left)),
            }
        }
        (KohaInvoicesBatch { reasons, invoices }, read)
    }
}

/// The invoice of `row`, its number and shipping cost fitted.
fn invoice(row: &KohaInvoiceRow, read: &mut InvoicesRead) -> Result<KohaInvoice, InvoiceLeftOut> {
    let vendor = row.vendor.ok_or(InvoiceLeftOut::NoVendor)?;
    let number = row
        .number
        .as_deref()
        .map(|number| fitted(number, MAX_INVOICE_NUMBER, &mut read.numbers_cut))
        .filter(|number| !number.is_empty())
        .unwrap_or_else(|| {
            read.numbers_given += 1;
            row.id.to_string()
        });
    let shipping = match row.shipping.as_deref() {
        None => None,
        Some(text) => {
            let kept =
                millionths(text, MAX_AMOUNT).and_then(|value| Amount::from_millionths(value).ok());
            read.shipping_dropped += usize::from(kept.is_none());
            kept
        }
    };
    read.messages += usize::from(row.message);
    let invoice = InvoiceDraft {
        number,
        shipped_on: row.shipped_on,
        billed_on: row.billed_on,
        shipping,
    }
    .checked()
    .map_err(|_| InvoiceLeftOut::Unreadable)?;
    Ok(KohaInvoice {
        koha_id: row.id,
        vendor,
        invoice,
        closed_on: row.closed_on,
        shipping_fund: row.shipping_fund,
        adjustments: Vec::new(),
    })
}

/// The adjustment of `row`, its reason named by the `ADJ_REASON` description.
fn adjustment(
    row: &KohaAdjustmentRow,
    reasons: &BTreeMap<String, String>,
    read: &mut InvoicesRead,
) -> Result<KohaInvoiceAdjustment, InvoiceLeftOut> {
    let amount = match row.amount.as_deref() {
        None => 0,
        Some(text) => millionths(text, MAX_AMOUNT).ok_or(InvoiceLeftOut::BadAmount)?,
    };
    let reason = row.reason.as_deref().map(|code| {
        let description = reasons.get(code).map_or(code, String::as_str);
        let mut fits = 0;
        let name = fitted(description, MAX_ADJUSTMENT_REASON, &mut fits);
        read.reasons_fitted += usize::from(fits > 0 || !reasons.contains_key(code));
        name
    });
    let note = row.note.as_deref().unwrap_or_default();
    let mut notes_cut = 0;
    let note = cut(note, MAX_ADJUSTMENT_NOTE, &mut notes_cut);
    let adjustment = Adjustment {
        amount,
        reason,
        note,
        encumber_while_open: row.encumber_open,
    }
    .checked()
    .map_err(|refusal| match refusal {
        AdjustmentRefusal::Empty => InvoiceLeftOut::Empty,
        _ => InvoiceLeftOut::Unreadable,
    })?;
    read.notes_cut += notes_cut;
    Ok(KohaInvoiceAdjustment {
        koha_id: row.id,
        adjustment,
        fund: row.fund,
    })
}

/// `text` with its control characters made spaces and cut to `limit` characters,
/// counting it in `fitted` when either changed it.
fn fitted(text: &str, limit: usize, fitted: &mut usize) -> String {
    let spaced: String = text
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect();
    let mut cuts = 0;
    let kept = cut(spaced.trim(), limit, &mut cuts);
    *fitted += usize::from(cuts > 0 || spaced != text);
    kept
}

/// The first `limit` characters of `text`, counting a cut in `cuts`.
fn cut(text: &str, limit: usize, cuts: &mut usize) -> String {
    if text.chars().count() > limit {
        *cuts += 1;
        text.chars().take(limit).collect()
    } else {
        text.to_owned()
    }
}

mod receipts;

pub use receipts::{KohaReceipt, KohaReceiptRow, RECEIPTS_PER_COMMAND, ReceiptsRead};

#[cfg(test)]
mod tests;
