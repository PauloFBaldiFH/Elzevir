// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's order lines for the switch: `aqorders`, `aqorders_items` and
//! `aqorders_transfers` read and turned into what the writer adds
//! (docs/specs/acquisitions/orders.md, item 27).
//!
//! The plan keeps Koha's numbers: the writer finds the basket through the baskets'
//! switch, the record through the catalog's, the fund through the budgets', the currency
//! through the currencies', the subscription through the serials' and the Items through
//! their Koha numbers. Prices come as Koha stored them, so the funds' totals stay equal.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::amount::{Amount, DecimalMark, parse_scaled};
use elzevir_domain::acquisitions::order_line::{LineStatus, MAX_LINE_NOTE};
use elzevir_domain::acquisitions::rate::{Discount, MAX_DISCOUNT, MAX_TAX_RATE, TaxRate};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, date, number, text};
use crate::edi::VendorRef;
use crate::order_cancellations::MAX_CANCEL_REASON;

#[cfg(test)]
mod tests;

/// How many lines one write takes.
pub const ORDER_LINES_PER_COMMAND: usize = 200;

/// Places of Koha's rates: `discount` (percent) and `tax_rate_on_ordering` (of one).
const RATE_PLACES: u32 = 4;

/// A row of `aqorders` as the dump has it, with its Items and the line it was moved
/// from; staff already as logins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaOrderLineRow {
    /// `ordernumber`, Koha's key.
    pub id: u64,
    /// `basketno`.
    pub basket: Option<u64>,
    /// `biblionumber`; none once Koha deleted the record.
    pub biblionumber: Option<u64>,
    /// `entrydate`.
    pub created: Option<Date>,
    /// The login of `created_by`, when the switch brings that staff account.
    pub creator: Option<String>,
    /// Whether `created_by` names someone the switch does not bring as staff.
    pub creator_missing: bool,
    /// `budget_id`, the fund.
    pub fund: Option<u64>,
    /// `currency`, Koha's name of it.
    pub currency: Option<String>,
    /// `quantity`, as written.
    pub quantity: Option<String>,
    /// `quantityreceived`, as written.
    pub received: Option<String>,
    /// `orderstatus`.
    pub status: Option<String>,
    /// The price columns, by name, as written.
    pub prices: BTreeMap<&'static str, String>,
    /// `uncertainprice`.
    pub uncertain: bool,
    /// `order_internalnote`.
    pub note: Option<String>,
    /// `order_vendornote`.
    pub vendor_note: Option<String>,
    /// `suppliers_report`.
    pub vendor_said: Option<String>,
    /// `suppliers_reference_qualifier`, `suppliers_reference_number` and `line_item_id`.
    pub vendor_ref: VendorRef,
    /// `estimated_delivery_date`.
    pub delivery_on: Option<Date>,
    /// `datecancellationprinted`.
    pub cancelled_on: Option<Date>,
    /// `cancellationreason`.
    pub cancel_reason: Option<String>,
    /// `subscriptionid`.
    pub subscription: Option<u64>,
    /// Whether `sort1` or `sort2` is filled; the Elzevir keeps neither.
    pub sorted: bool,
    /// The `itemnumber`s of its `aqorders_items`.
    pub items: BTreeSet<u64>,
    /// The line it was moved from by `aqorders_transfers`, and the day.
    pub moved_from: Option<(u64, Date)>,
}

/// The price columns of `aqorders` read, in millionths, and its two rates.
const PRICE_COLUMNS: [&str; 14] = [
    "listprice",
    "rrp",
    "rrp_tax_excluded",
    "rrp_tax_included",
    "replacementprice",
    "ecost",
    "ecost_tax_excluded",
    "ecost_tax_included",
    "unitprice",
    "unitprice_tax_excluded",
    "unitprice_tax_included",
    "tax_value_on_ordering",
    "discount",
    "tax_rate_on_ordering",
];

/// A line's terms and prices as Koha stored them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaLinePrices {
    /// `listprice`, in the line's currency.
    pub list_price: Amount,
    /// `discount`.
    pub discount: Discount,
    /// `tax_rate_on_ordering`.
    pub tax_rate: TaxRate,
    /// `replacementprice`, when Koha has one; kept as typed.
    pub typed_replacement: Option<Amount>,
    /// `unitprice`, when Koha has one; kept as typed.
    pub typed_unit: Option<Amount>,
    /// `rrp`.
    pub retail: Amount,
    /// `replacementprice`, or nothing.
    pub replacement: Amount,
    /// `ecost`.
    pub estimated: Amount,
    /// `unitprice`, or the estimated cost when Koha has none.
    pub unit: Amount,
    /// `rrp_tax_included`.
    pub retail_tax_included: Amount,
    /// `rrp_tax_excluded`.
    pub retail_tax_excluded: Amount,
    /// `ecost_tax_included`.
    pub estimated_tax_included: Amount,
    /// `ecost_tax_excluded`.
    pub estimated_tax_excluded: Amount,
    /// `unitprice_tax_included`.
    pub unit_tax_included: Amount,
    /// `unitprice_tax_excluded`.
    pub unit_tax_excluded: Amount,
    /// `tax_value_on_ordering`.
    pub tax_value: Amount,
}

/// A Koha order line, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaOrderLine {
    /// Koha's `ordernumber`, kept at the edge.
    pub koha_id: u64,
    /// Koha's number of its basket.
    pub basket: u64,
    /// Koha's `biblionumber` of the record bought.
    pub biblionumber: u64,
    /// Koha's number of its fund.
    pub fund: u64,
    /// Koha's name of its currency; none takes no currency, at rate one.
    pub currency: Option<String>,
    /// The day it was created; none takes its basket's.
    pub created_on: Option<Date>,
    /// The login of who created it.
    pub creator: Option<String>,
    /// Its status.
    pub status: LineStatus,
    /// Copies ordered.
    pub quantity: u16,
    /// Copies received.
    pub received: u16,
    /// Terms and prices.
    pub prices: KohaLinePrices,
    /// Whether the price is uncertain.
    pub uncertain: bool,
    /// The staff note.
    pub note: String,
    /// The note for the vendor.
    pub vendor_note: String,
    /// What the vendor said of it by EDIFACT.
    pub vendor_said: String,
    /// What the vendor calls it by EDIFACT (edifact.md, item 105).
    #[serde(default)]
    pub vendor_ref: VendorRef,
    /// The expected delivery day.
    pub delivery_on: Option<Date>,
    /// For a cancelled line: the day (its creation day when Koha has none) and reason.
    pub cancelled: Option<(Option<Date>, Option<String>)>,
    /// Koha's number of the subscription it pays for.
    pub subscription: Option<u64>,
    /// Koha's numbers of its Items.
    pub items: Vec<u64>,
    /// Koha's number of the line it was moved from, and the day.
    pub moved_from: Option<(u64, Date)>,
}

/// Why a Koha order line does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LineLeftOut {
    /// It names no basket.
    NoBasket,
    /// Koha deleted its record, which the catalog's switch does not bring.
    RecordDeleted,
    /// It names no fund.
    NoFund,
    /// A quantity that is not a whole number from 0 to 65,535.
    Quantity,
    /// A status the Elzevir does not know.
    Status,
    /// A price, discount or tax rate that is negative or unreadable.
    Price,
}

/// What reading the lines found, for the report (item 27).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderLinesRead {
    /// Lines that do not come, by Koha number.
    pub left: Vec<(u64, LineLeftOut)>,
    /// Notes and reasons cut to what the Elzevir keeps.
    pub texts_cut: usize,
    /// Lines with `sort1` or `sort2`, which the Elzevir does not keep.
    pub sorted: usize,
    /// Creators whose staff account the switch does not bring.
    pub staff_missing: usize,
}

/// The staff logins the switch brings, by Koha `borrowernumber`.
fn staff_logins(tables: &BTreeMap<Table, Vec<Row>>, plan: &KohaPlan) -> BTreeMap<u64, String> {
    let logins: BTreeSet<&str> = plan
        .staff_accounts
        .accounts
        .iter()
        .map(|account| account.login.as_str())
        .collect();
    tables
        .get(&Table::Borrowers)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|row| {
            let login = text(row, "userid").filter(|login| logins.contains(login.as_str()))?;
            Some((number(text(row, "borrowernumber").as_deref())?, login))
        })
        .collect()
}

/// The Items of each line and the line each was moved from, by Koha number.
type Links = (BTreeMap<u64, BTreeSet<u64>>, BTreeMap<u64, (u64, Date)>);

fn links(tables: &BTreeMap<Table, Vec<Row>>) -> Links {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut items: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for row in rows(Table::OrderItems) {
        let line = number(text(row, "ordernumber").as_deref());
        let item = number(text(row, "itemnumber").as_deref());
        if let (Some(line), Some(item)) = (line, item) {
            items.entry(line).or_default().insert(item);
        }
    }
    let moved = rows(Table::OrderTransfers)
        .iter()
        .filter_map(|row| {
            let from = number(text(row, "ordernumber_from").as_deref())?;
            let to = number(text(row, "ordernumber_to").as_deref())?;
            Some((to, (from, date(text(row, "timestamp").as_deref())?)))
        })
        .collect();
    (items, moved)
}

/// Reads the order line tables into the plan, after the staff (item 27).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let staff = staff_logins(tables, plan);
    let (mut items, mut moved) = links(tables);
    for row in tables
        .get(&Table::OrderLines)
        .map_or(&[][..], Vec::as_slice)
    {
        let Some(id) = number(text(row, "ordernumber").as_deref()) else {
            continue;
        };
        let created_by = number(text(row, "created_by").as_deref());
        let creator = created_by.and_then(|borrower| staff.get(&borrower).cloned());
        let prices = PRICE_COLUMNS
            .iter()
            .filter_map(|column| Some((*column, text(row, column)?)))
            .collect();
        plan.order_lines.push(KohaOrderLineRow {
            id,
            basket: number(text(row, "basketno").as_deref()),
            biblionumber: number(text(row, "biblionumber").as_deref()),
            created: date(text(row, "entrydate").as_deref()),
            creator_missing: created_by.is_some() && creator.is_none(),
            creator,
            fund: number(text(row, "budget_id").as_deref()),
            currency: text(row, "currency"),
            quantity: text(row, "quantity"),
            received: text(row, "quantityreceived"),
            status: text(row, "orderstatus"),
            prices,
            uncertain: text(row, "uncertainprice").is_some_and(|value| value != "0"),
            note: text(row, "order_internalnote"),
            vendor_note: text(row, "order_vendornote"),
            vendor_said: text(row, "suppliers_report"),
            vendor_ref: vendor_ref(row),
            delivery_on: date(text(row, "estimated_delivery_date").as_deref()),
            cancelled_on: date(text(row, "datecancellationprinted").as_deref()),
            cancel_reason: text(row, "cancellationreason"),
            subscription: number(text(row, "subscriptionid").as_deref()),
            sorted: text(row, "sort1").is_some() || text(row, "sort2").is_some(),
            items: items.remove(&id).unwrap_or_default(),
            moved_from: moved.remove(&id),
        });
    }
    plan.order_lines.sort_by_key(|row| row.id);
}

/// `text` with control characters other than line breaks turned to spaces, cut to
/// `limit` characters, counting a cut in `cut`.
fn fitted(text: &str, limit: usize, cut: &mut usize) -> String {
    let clean: String = text
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() && !matches!(c, '\n' | '\r' | '\t') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let kept: String = clean.chars().take(limit).collect();
    *cut += usize::from(kept.len() < clean.len());
    kept.trim().to_owned()
}

/// A whole number from 0 to 65,535; none is 0.
fn count(text: Option<&str>) -> Option<u16> {
    text.map_or(Some(0), |text| text.parse().ok())
}

impl KohaOrderLineRow {
    /// The price column `column` in millionths: `Ok(None)` when Koha has none,
    /// `Err(())` when negative or unreadable.
    fn amount(&self, column: &str) -> Result<Option<Amount>, ()> {
        self.prices.get(column).map_or(Ok(None), |text| {
            parse_scaled(text, 6, DecimalMark::Point, i64::MAX)
                .ok()
                .and_then(|value| Amount::from_millionths(value).ok())
                .map(Some)
                .ok_or(())
        })
    }

    /// A rate column with four places from 0 to `max`; none is 0.
    fn rate(&self, column: &str, max: i64) -> Result<i64, ()> {
        self.prices.get(column).map_or(Ok(0), |text| {
            parse_scaled(text, RATE_PLACES, DecimalMark::Point, max).map_err(drop)
        })
    }

    /// The terms and prices as Koha stored them (item 27).
    fn line_prices(&self) -> Result<KohaLinePrices, ()> {
        let amount = |column| self.amount(column).map(Option::unwrap_or_default);
        // Koha keeps the discount in percent and the tax rate as a fraction of one,
        // both with four places: the Elzevir's ten-thousandths of each.
        let discount =
            Discount::from_ten_thousandths(self.rate("discount", MAX_DISCOUNT)?).map_err(drop)?;
        let tax_rate =
            TaxRate::from_ten_thousandths(self.rate("tax_rate_on_ordering", MAX_TAX_RATE)?)
                .map_err(drop)?;
        let estimated = amount("ecost")?;
        let typed_unit = self.amount("unitprice")?;
        let typed_replacement = self.amount("replacementprice")?;
        Ok(KohaLinePrices {
            list_price: amount("listprice")?,
            discount,
            tax_rate,
            typed_replacement,
            typed_unit,
            retail: amount("rrp")?,
            replacement: typed_replacement.unwrap_or_default(),
            estimated,
            unit: typed_unit.unwrap_or(estimated),
            retail_tax_included: amount("rrp_tax_included")?,
            retail_tax_excluded: amount("rrp_tax_excluded")?,
            estimated_tax_included: amount("ecost_tax_included")?,
            estimated_tax_excluded: amount("ecost_tax_excluded")?,
            unit_tax_included: amount("unitprice_tax_included")?,
            unit_tax_excluded: amount("unitprice_tax_excluded")?,
            tax_value: amount("tax_value_on_ordering")?,
        })
    }
}

impl KohaPlan {
    /// The order lines that come, and what was left out or changed (item 27).
    #[must_use]
    pub fn order_lines_batch(&self) -> (Vec<KohaOrderLine>, OrderLinesRead) {
        let mut read = OrderLinesRead::default();
        let mut lines = Vec::new();
        for row in &self.order_lines {
            read.staff_missing += usize::from(row.creator_missing);
            read.sorted += usize::from(row.sorted);
            match line(row, &mut read) {
                Ok(line) => lines.push(line),
                Err(why) => read.left.push((row.id, why)),
            }
        }
        (lines, read)
    }
}

/// What the vendor calls a line. A number that does not say what it is of is no reference.
fn vendor_ref(row: &Row) -> VendorRef {
    let qualifier = text(row, "suppliers_reference_qualifier")
        .filter(|qualifier| ["QLI", "SLI"].contains(&qualifier.as_str()));
    let number = text(row, "suppliers_reference_number");
    let (qualifier, number) = qualifier.zip(number).unwrap_or_default();
    VendorRef {
        qualifier,
        number,
        product: text(row, "line_item_id").unwrap_or_default(),
    }
}

/// A Koha order line as the Elzevir keeps it.
fn line(row: &KohaOrderLineRow, read: &mut OrderLinesRead) -> Result<KohaOrderLine, LineLeftOut> {
    let basket = row.basket.ok_or(LineLeftOut::NoBasket)?;
    let biblionumber = row.biblionumber.ok_or(LineLeftOut::RecordDeleted)?;
    let fund = row.fund.ok_or(LineLeftOut::NoFund)?;
    let quantity = count(row.quantity.as_deref()).ok_or(LineLeftOut::Quantity)?;
    let received = count(row.received.as_deref()).ok_or(LineLeftOut::Quantity)?;
    // Koha's column defaults to new.
    let status = row
        .status
        .as_deref()
        .map_or(Some(LineStatus::New), LineStatus::from_name)
        .ok_or(LineLeftOut::Status)?;
    let prices = row.line_prices().map_err(|()| LineLeftOut::Price)?;
    let mut note = |text: Option<&str>, limit| {
        text.map(|text| fitted(text, limit, &mut read.texts_cut))
            .unwrap_or_default()
    };
    let cancelled = (status == LineStatus::Cancelled).then(|| {
        let reason = note(row.cancel_reason.as_deref(), MAX_CANCEL_REASON);
        (
            row.cancelled_on.or(row.created),
            (!reason.is_empty()).then_some(reason),
        )
    });
    Ok(KohaOrderLine {
        koha_id: row.id,
        basket,
        biblionumber,
        fund,
        currency: row.currency.clone(),
        created_on: row.created,
        creator: row.creator.clone(),
        status,
        quantity,
        received,
        prices,
        uncertain: row.uncertain,
        note: note(row.note.as_deref(), MAX_LINE_NOTE),
        vendor_note: note(row.vendor_note.as_deref(), MAX_LINE_NOTE),
        vendor_said: note(row.vendor_said.as_deref(), crate::edi::MAX_SAID),
        vendor_ref: row.vendor_ref.clone(),
        delivery_on: row.delivery_on,
        cancelled,
        subscription: row.subscription,
        items: row.items.iter().copied().collect(),
        moved_from: row.moved_from,
    })
}
