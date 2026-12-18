// SPDX-License-Identifier: GPL-3.0-or-later
//! The basket groups, baskets and order lines, by Koha number
//! (docs/specs/acquisitions/orders.md, item 27).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::amount::Amount;
use jiff::civil::Date;

use super::{Cause, Footprint, Table, TableCheck, Unexplained, extras, sorted};
use crate::koha_migration::{BasketLeftOut, KohaBasket, KohaOrderLine, KohaPlan, LineLeftOut};

/// A basket group as the Elzevir holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundGroup {
    /// The Koha number of its vendor, when the vendor came from Koha.
    pub vendor: Option<String>,
    /// Its name.
    pub name: String,
    /// Whether it is closed.
    pub closed: bool,
}

/// A basket as the Elzevir holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundBasket {
    /// The Koha number of its vendor, when the vendor came from Koha.
    pub vendor: Option<String>,
    /// Its name.
    pub name: String,
    /// The day it was created.
    pub created_on: Date,
    /// The day it was closed.
    pub closed_on: Option<Date>,
    /// Whether it is standing.
    pub standing: bool,
    /// The Koha number of its group, when the group came from Koha.
    pub group: Option<String>,
}

/// An order line as the Elzevir holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundLine {
    /// The Koha number of its basket.
    pub basket: Option<String>,
    /// The `biblionumber` of its record.
    pub biblionumber: Option<String>,
    /// The Koha number of its fund.
    pub fund: Option<String>,
    /// The code of its currency.
    pub currency: Option<String>,
    /// Its status, as stored (Koha's names).
    pub status: String,
    /// Copies ordered.
    pub quantity: i64,
    /// Copies received.
    pub received: i64,
    /// List price, retail price, estimated cost, unit price and tax value, in millionths.
    pub prices: [i64; 5],
    /// The `itemnumber`s of its Items.
    pub items: BTreeSet<String>,
}

/// Why a basket group, basket or line is not in the Elzevir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OrderCause {
    /// The reading left the basket out.
    Basket(BasketLeftOut),
    /// The group names no vendor or cannot be kept.
    GroupUnkept,
    /// The reading left the line out.
    Line(LineLeftOut),
    /// What it names did not come.
    Missing(OrderPart),
}

/// What a basket group, basket or line names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum OrderPart {
    /// Its vendor.
    Vendor,
    /// Its basket.
    Basket,
    /// Its record, as one Instance.
    Record,
    /// Its fund.
    Fund,
    /// Its currency.
    Currency,
}

fn explain(check: &mut TableCheck, why: OrderCause, number: &str) {
    check.explain(Cause::Order(why), number);
}

fn differ_where(check: &mut TableCheck, number: &str, columns: &[(&'static str, bool)]) {
    for (column, same) in columns {
        if !same {
            check.differ(number, Unexplained::Field(column));
        }
    }
}

/// Compares each basket group of the dump with the one the switch wrote under its Koha
/// number: vendor, name and whether it is closed.
#[must_use]
pub fn basket_groups(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::BasketGroups);
    let (batch, _) = plan.baskets_batch();
    let kept: BTreeMap<String, _> = batch
        .groups
        .iter()
        .map(|group| (group.koha_id.to_string(), group))
        .collect();
    let mut seen = BTreeSet::new();
    for row in &plan.basket_groups {
        let number = row.id.to_string();
        check.in_dump += 1;
        let Some(expected) = kept.get(&number) else {
            explain(&mut check, OrderCause::GroupUnkept, &number);
            continue;
        };
        let vendor = expected.vendor.to_string();
        let Some(stored) = found.basket_groups.get(&number) else {
            if found.vendors.contains_key(&vendor) {
                check.differ(&number, Unexplained::Missing);
            } else {
                explain(&mut check, OrderCause::Missing(OrderPart::Vendor), &number);
            }
            continue;
        };
        check.arrived += 1;
        differ_where(
            &mut check,
            &number,
            &[
                ("booksellerid", stored.vendor.as_ref() == Some(&vendor)),
                ("name", stored.name == expected.group.name),
                ("closed", stored.closed == expected.closed),
            ],
        );
        seen.insert(number);
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.basket_groups.iter(), &seen);
    sorted(check)
}

/// The group basket `expected` stays in: one that came, of its vendor, while it is
/// closed (item 27).
fn group_kept(expected: &KohaBasket, found: &Footprint) -> Option<String> {
    let group = expected.group?.to_string();
    let vendor = expected.vendor.to_string();
    let came = found.basket_groups.get(&group)?;
    (came.vendor.as_ref() == Some(&vendor) && expected.closed_on.is_some()).then_some(group)
}

/// Compares each basket of the dump with the one the switch wrote under its Koha
/// number: vendor, name, days, standing and group.
#[must_use]
pub fn baskets(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Baskets);
    let (batch, read) = plan.baskets_batch();
    let kept: BTreeMap<String, &KohaBasket> = batch
        .baskets
        .iter()
        .map(|basket| (basket.koha_id.to_string(), basket))
        .collect();
    let left: BTreeMap<String, BasketLeftOut> = read
        .baskets_left
        .iter()
        .map(|(id, why)| (id.to_string(), *why))
        .collect();
    let mut seen = BTreeSet::new();
    for row in &plan.baskets {
        let number = row.id.to_string();
        check.in_dump += 1;
        if let Some(why) = left.get(&number) {
            explain(&mut check, OrderCause::Basket(*why), &number);
            continue;
        }
        let Some(expected) = kept.get(&number) else {
            continue;
        };
        let vendor = expected.vendor.to_string();
        let Some(stored) = found.baskets.get(&number) else {
            if found.vendors.contains_key(&vendor) {
                check.differ(&number, Unexplained::Missing);
            } else {
                explain(&mut check, OrderCause::Missing(OrderPart::Vendor), &number);
            }
            continue;
        };
        check.arrived += 1;
        differ_where(
            &mut check,
            &number,
            &[
                ("booksellerid", stored.vendor.as_ref() == Some(&vendor)),
                ("basketname", stored.name == expected.basket.name),
                ("creationdate", stored.created_on == expected.created_on),
                ("closedate", stored.closed_on == expected.closed_on),
                ("is_standing", stored.standing == expected.basket.standing),
                ("basketgroupid", stored.group == group_kept(expected, found)),
            ],
        );
        seen.insert(number);
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.baskets.iter(), &seen);
    sorted(check)
}

/// What a line names that did not come, in the writer's order.
fn line_part_missing(expected: &KohaOrderLine, found: &Footprint) -> Option<OrderPart> {
    let one_record = found
        .records
        .get(&expected.biblionumber.to_string())
        .is_some_and(|instances| instances.len() == 1);
    if !found.baskets.contains_key(&expected.basket.to_string()) {
        Some(OrderPart::Basket)
    } else if !one_record {
        Some(OrderPart::Record)
    } else if !found.funds.contains_key(&expected.fund.to_string()) {
        Some(OrderPart::Fund)
    } else if expected
        .currency
        .as_ref()
        .is_some_and(|name| !found.currencies.contains_key(name))
    {
        Some(OrderPart::Currency)
    } else {
        None
    }
}

/// The columns where `stored` differs from line `expected`.
fn line_columns(
    stored: &FoundLine,
    expected: &KohaOrderLine,
    found: &Footprint,
) -> Vec<(&'static str, bool)> {
    let currency = expected
        .currency
        .as_ref()
        .and_then(|name| found.currencies.get(name))
        .map(|currency| currency.code.as_str().to_owned());
    let prices = &expected.prices;
    let millionths = |amounts: [Amount; 5]| amounts.map(Amount::millionths);
    let [list, retail, estimated, unit, tax] = millionths([
        prices.list_price,
        prices.retail,
        prices.estimated,
        prices.unit,
        prices.tax_value,
    ]);
    // Only the Items that came can be linked.
    let items: BTreeSet<String> = expected
        .items
        .iter()
        .map(u64::to_string)
        .filter(|item| found.items.contains_key(item))
        .collect();
    vec![
        (
            "basketno",
            stored.basket == Some(expected.basket.to_string()),
        ),
        (
            "biblionumber",
            stored.biblionumber == Some(expected.biblionumber.to_string()),
        ),
        ("budget_id", stored.fund == Some(expected.fund.to_string())),
        ("currency", stored.currency == currency),
        ("orderstatus", stored.status == expected.status.as_str()),
        ("quantity", stored.quantity == i64::from(expected.quantity)),
        (
            "quantityreceived",
            stored.received == i64::from(expected.received),
        ),
        ("listprice", stored.prices[0] == list),
        ("rrp", stored.prices[1] == retail),
        ("ecost", stored.prices[2] == estimated),
        ("unitprice", stored.prices[3] == unit),
        ("tax_value_on_ordering", stored.prices[4] == tax),
        ("aqorders_items", stored.items == items),
    ]
}

/// Compares each order line of the dump with the one the switch wrote under its Koha
/// number: basket, record, fund, currency, status, quantities, prices and Items.
#[must_use]
pub fn order_lines(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::OrderLines);
    let (lines, read) = plan.order_lines_batch();
    let kept: BTreeMap<String, &KohaOrderLine> = lines
        .iter()
        .map(|line| (line.koha_id.to_string(), line))
        .collect();
    let left: BTreeMap<String, LineLeftOut> = read
        .left
        .iter()
        .map(|(id, why)| (id.to_string(), *why))
        .collect();
    let mut seen = BTreeSet::new();
    for row in &plan.order_lines {
        let number = row.id.to_string();
        check.in_dump += 1;
        if let Some(why) = left.get(&number) {
            explain(&mut check, OrderCause::Line(*why), &number);
            continue;
        }
        let Some(expected) = kept.get(&number) else {
            continue;
        };
        let Some(stored) = found.order_lines.get(&number) else {
            match line_part_missing(expected, found) {
                Some(part) => explain(&mut check, OrderCause::Missing(part), &number),
                None => check.differ(&number, Unexplained::Missing),
            }
            continue;
        };
        check.arrived += 1;
        differ_where(&mut check, &number, &line_columns(stored, expected, found));
        seen.insert(number);
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.order_lines.iter(), &seen);
    sorted(check)
}
