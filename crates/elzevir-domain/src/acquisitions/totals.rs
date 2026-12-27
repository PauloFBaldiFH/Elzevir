// SPDX-License-Identifier: GPL-3.0-or-later
//! What each fund has ordered, spent and still has available, and the warnings a fund
//! gives when an order would pass its thresholds (docs/specs/acquisitions/budgets.md,
//! items 16 to 20).
//!
//! The order lines and invoices are given as plain costs, so the rules stay the same
//! whatever stores them (tasks 11.4 to 11.6).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::amount::Amount;
use super::fund::{FundId, FundNode, Percent};

/// Millionths in a cent.
const CENT: i128 = 10_000;

/// A sum of money in millionths of the active currency, which may be negative: an
/// invoice adjustment can be a credit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Balance(i128);

impl Balance {
    /// Nothing.
    pub const ZERO: Self = Self(0);

    /// A balance of `millionths`.
    #[must_use]
    pub const fn from_millionths(millionths: i128) -> Self {
        Self(millionths)
    }

    /// The balance in millionths.
    #[must_use]
    pub const fn millionths(self) -> i128 {
        self.0
    }

    /// The balance in cents, rounded half away from zero, for display.
    #[must_use]
    pub const fn cents(self) -> i128 {
        round_to_cents(self.0)
    }
}

impl From<Amount> for Balance {
    fn from(amount: Amount) -> Self {
        Self(i128::from(amount.millionths()))
    }
}

impl std::ops::Add for Balance {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0.saturating_add(other.0))
    }
}

impl std::ops::Sub for Balance {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }
}

impl fmt::Display for Balance {
    /// The balance to the cent with a point and no grouping, `-1234.56`; the web writes
    /// it in the reader's language.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cents = self.cents();
        let sign = if cents < 0 { "-" } else { "" };
        let cents = cents.unsigned_abs();
        write!(formatter, "{sign}{}.{:02}", cents / 100, cents % 100)
    }
}

/// `millionths` rounded to whole cents, halves away from zero.
const fn round_to_cents(millionths: i128) -> i128 {
    if millionths >= 0 {
        (millionths + CENT / 2) / CENT
    } else {
        -((-millionths + CENT / 2) / CENT)
    }
}

/// How unit prices are rounded before they are multiplied by the quantity (item 19).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriceRounding {
    /// Prices keep their millionths. Koha: `OrderPriceRounding` empty.
    #[default]
    Exact,
    /// Each price is rounded to the cent, halves away from zero. Koha:
    /// `OrderPriceRounding` `nearest_cent`.
    NearestCent,
}

impl PriceRounding {
    /// The name it is kept with, which is also Koha's but for the empty one.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::NearestCent => "nearest_cent",
        }
    }

    /// The one kept as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Exact, Self::NearestCent]
            .into_iter()
            .find(|rounding| rounding.name() == name)
    }

    /// `price` as summed.
    ///
    /// Koha: `C4::Acquisition::get_rounding_sql`, `CAST(x*100 AS SIGNED)/100`.
    #[must_use]
    pub const fn round(self, price: i128) -> i128 {
        match self {
            Self::Exact => price,
            Self::NearestCent => round_to_cents(price) * CENT,
        }
    }
}

/// The library's choices for summing a fund (item 19).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FundValues {
    /// Whether prices are summed with tax. Koha: `CalculateFundValuesIncludingTax`.
    pub include_tax: bool,
    /// How prices are rounded. Koha: `OrderPriceRounding`.
    pub rounding: PriceRounding,
}

impl Default for FundValues {
    /// As Koha's defaults: with tax, no rounding.
    fn default() -> Self {
        Self {
            include_tax: true,
            rounding: PriceRounding::Exact,
        }
    }
}

/// A price with and without tax, in millionths; either may be unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Price {
    /// With tax included.
    pub tax_included: Option<i64>,
    /// With tax excluded.
    pub tax_excluded: Option<i64>,
}

impl Price {
    /// The side the library sums. Koha: `C4::Budgets::FieldsForCalculatingFundValues`.
    #[must_use]
    pub const fn summed(self, values: FundValues) -> Option<i64> {
        if values.include_tax {
            self.tax_included
        } else {
            self.tax_excluded
        }
    }
}

/// Where an order line stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineState {
    /// Ordered, nothing received yet: it counts as ordered.
    Ordered,
    /// Something received: it counts as spent. A partial receipt splits the line, so
    /// the received part is a line of its own (item 17).
    Received,
    /// Cancelled: it counts nowhere.
    Cancelled,
}

/// What an order line costs its fund.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCost {
    /// The fund it is charged to.
    pub fund: FundId,
    /// How many copies.
    pub quantity: i64,
    /// Where it stands.
    pub state: LineState,
    /// The estimated cost of one copy.
    pub estimated: Price,
    /// The unit price paid for one copy, once received.
    pub unit: Price,
}

/// An invoice adjustment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdjustmentCost {
    /// The fund it is charged to, if any.
    pub fund: Option<FundId>,
    /// The amount in millionths; a credit is negative.
    pub amount: i64,
    /// Whether it counts as ordered while the invoice is open.
    pub encumber_while_open: bool,
}

/// What an invoice costs the funds besides its lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceCost {
    /// Whether the invoice is closed.
    pub closed: bool,
    /// Its shipping cost and the fund it is charged to.
    pub shipping: Option<(FundId, i64)>,
    /// Its adjustments.
    pub adjustments: Vec<AdjustmentCost>,
}

/// What a total was summed from: positions in the slices given to [`fund_totals`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// An order line.
    Line(usize),
    /// An invoice's shipping cost.
    Shipping(usize),
    /// An invoice adjustment.
    Adjustment {
        /// The invoice.
        invoice: usize,
        /// The adjustment within it.
        adjustment: usize,
    },
}

/// Ordered and spent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    /// Ordered and not received.
    pub ordered: Balance,
    /// Received and invoiced.
    pub spent: Balance,
}

impl Totals {
    /// Ordered plus spent: what the fund has used.
    #[must_use]
    pub fn used(self) -> Balance {
        self.ordered + self.spent
    }

    /// Remaining allocation after the charges in these totals, including overdrafts.
    #[must_use]
    pub fn available(self, allocated: Amount) -> Balance {
        Balance::from(allocated) - self.used()
    }
}

/// A fund's totals (items 17, 18 and 20).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FundTotals {
    /// The fund's own lines and invoice costs.
    pub own: Totals,
    /// Its own and every fund's under it.
    pub subtree: Totals,
    /// Allocated minus its own ordered and spent.
    pub available: Balance,
    /// Allocated minus the subtree's ordered and spent.
    pub available_subtree: Balance,
    /// What its own ordered amount was summed from.
    pub ordered_from: Vec<Source>,
    /// What its own spent amount was summed from.
    pub spent_from: Vec<Source>,
}

/// One cost charged to a fund, as ordered or as spent.
struct Charge {
    fund: FundId,
    amount: i128,
    spent: bool,
    source: Source,
}

/// What `line` charges its fund, and whether as spent rather than ordered; `None` for a
/// cancelled line or one whose price is unknown.
///
/// Koha: `C4::Budgets::GetBudgetOrdered` and `GetBudgetSpent`, the `aqorders` part:
/// an ordered line counts its estimated cost, a received one its unit price or, when
/// that is unknown, its estimated cost; each rounded, then times the quantity. A line
/// whose price is unknown adds nothing, as SQL's `SUM` skips it.
#[must_use]
pub fn line_charge(line: &LineCost, values: FundValues) -> Option<(Balance, bool)> {
    let (price, spent) = match line.state {
        LineState::Ordered => (line.estimated.summed(values), false),
        LineState::Received => (
            line.unit
                .summed(values)
                .or_else(|| line.estimated.summed(values)),
            true,
        ),
        LineState::Cancelled => return None,
    };
    let price = values.rounding.round(i128::from(price?));
    Some((
        Balance(price.saturating_mul(i128::from(line.quantity))),
        spent,
    ))
}

/// The charges of the order lines.
fn line_charges(lines: &[LineCost], values: FundValues) -> impl Iterator<Item = Charge> + '_ {
    lines.iter().enumerate().filter_map(move |(index, line)| {
        let (amount, spent) = line_charge(line, values)?;
        Some(Charge {
            fund: line.fund,
            amount: amount.0,
            spent,
            source: Source::Line(index),
        })
    })
}

/// The charges of the invoices.
///
/// Koha: `C4::Budgets::GetBudgetSpent` and `GetBudgetOrdered`, the invoice part: the
/// shipping cost is spent whether the invoice is open or not; an adjustment is spent
/// once the invoice is closed and ordered while it is open only when it says so, and
/// counts nowhere otherwise. Neither is rounded.
fn invoice_charges(invoices: &[InvoiceCost]) -> impl Iterator<Item = Charge> + '_ {
    invoices.iter().enumerate().flat_map(|(index, invoice)| {
        let shipping = invoice.shipping.map(|(fund, amount)| Charge {
            fund,
            amount: i128::from(amount),
            spent: true,
            source: Source::Shipping(index),
        });
        let adjustments =
            invoice
                .adjustments
                .iter()
                .enumerate()
                .filter_map(move |(position, adjustment)| {
                    let spent = invoice.closed;
                    if !spent && !adjustment.encumber_while_open {
                        return None;
                    }
                    Some(Charge {
                        fund: adjustment.fund?,
                        amount: i128::from(adjustment.amount),
                        spent,
                        source: Source::Adjustment {
                            invoice: index,
                            adjustment: position,
                        },
                    })
                });
        shipping.into_iter().chain(adjustments)
    })
}

/// What `invoices` charge fund `fund` itself: their shipping costs and adjustments, as
/// [`fund_totals`] counts them, for a total read one fund at a time (the fund's warnings
/// when a line is saved, the fund report).
///
/// Koha: `C4::Budgets::GetBudgetSpent` and `GetBudgetOrdered`, the invoice part.
#[must_use]
pub fn invoice_totals(fund: FundId, invoices: &[InvoiceCost]) -> Totals {
    invoice_charges(invoices)
        .filter(|charge| charge.fund == fund)
        .fold(Totals::default(), |sum, charge| {
            let amount = Balance(charge.amount);
            if charge.spent {
                Totals {
                    spent: sum.spent + amount,
                    ..sum
                }
            } else {
                Totals {
                    ordered: sum.ordered + amount,
                    ..sum
                }
            }
        })
}

/// Every fund under `fund`, at any depth, not counting it. A loop in the parents, which
/// the writer never stores, stops at the first fund seen twice.
fn descendants(fund: FundId, children: &BTreeMap<FundId, Vec<FundId>>) -> BTreeSet<FundId> {
    let mut seen = BTreeSet::new();
    let mut stack = vec![fund];
    while let Some(next) = stack.pop() {
        for child in children.get(&next).into_iter().flatten() {
            if *child != fund && seen.insert(*child) {
                stack.push(*child);
            }
        }
    }
    seen
}

/// The totals of every fund in `funds`, from the order lines and invoices charged to
/// them (items 17 to 20). Costs charged to a fund not in `funds` are left out.
///
/// Koha: `C4::Budgets::GetBudgetOrdered`, `GetBudgetSpent`, `GetBudgetHierarchyOrdered`,
/// `GetBudgetHierarchySpent`; available as `admin/aqbudgets.pl` computes it.
#[must_use]
pub fn fund_totals(
    funds: &[FundNode],
    lines: &[LineCost],
    invoices: &[InvoiceCost],
    values: FundValues,
) -> BTreeMap<FundId, FundTotals> {
    let mut totals: BTreeMap<FundId, FundTotals> = funds
        .iter()
        .map(|fund| (fund.id, FundTotals::default()))
        .collect();
    for charge in line_charges(lines, values).chain(invoice_charges(invoices)) {
        let Some(fund) = totals.get_mut(&charge.fund) else {
            continue;
        };
        let amount = Balance(charge.amount);
        if charge.spent {
            fund.own.spent = fund.own.spent + amount;
            fund.spent_from.push(charge.source);
        } else {
            fund.own.ordered = fund.own.ordered + amount;
            fund.ordered_from.push(charge.source);
        }
    }
    let mut children: BTreeMap<FundId, Vec<FundId>> = BTreeMap::new();
    for fund in funds {
        if let Some(parent) = fund.parent {
            children.entry(parent).or_default().push(fund.id);
        }
    }
    let own: BTreeMap<FundId, Totals> = totals.iter().map(|(id, fund)| (*id, fund.own)).collect();
    for fund in funds {
        let subtree = descendants(fund.id, &children)
            .into_iter()
            .filter_map(|id| own.get(&id))
            .fold(
                own.get(&fund.id).copied().unwrap_or_default(),
                |sum, below| Totals {
                    ordered: sum.ordered + below.ordered,
                    spent: sum.spent + below.spent,
                },
            );
        if let Some(totals) = totals.get_mut(&fund.id) {
            totals.subtree = subtree;
            totals.available = totals.own.available(fund.allocated);
            totals.available_subtree = subtree.available(fund.allocated);
        }
    }
    totals
}

/// What a fund leaves unspent at the year close: its amount less what it and every fund
/// under it spent, when that is more than nothing; what is ordered and not received is not
/// subtracted (budgets.md, item 25). The amount is capped at the largest a fund holds.
///
/// Koha: `C4::Budgets::MoveOrders`, `move_remaining_unspent`: `budget_amount` less
/// `GetBudgetHierarchySpent`, moved only when positive.
#[must_use]
pub fn unspent(allocated: Amount, subtree_spent: Balance) -> Amount {
    Amount::clamped((Balance::from(allocated) - subtree_spent).millionths())
}

/// What a fund's thresholds and amount say about its use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FundWarning {
    /// More than is available.
    OverAvailable {
        /// What was available before.
        available: Balance,
    },
    /// Past the percentage of the allocated amount.
    OverPercent {
        /// The percentage.
        percent: Percent,
    },
    /// Past the amount.
    OverAmount {
        /// The amount.
        amount: Amount,
    },
}

/// A fund's allocated amount and warning thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    /// What it was given.
    pub allocated: Amount,
    /// Warn past this share of `allocated`.
    pub percent: Option<Percent>,
    /// Warn past this amount.
    pub amount: Option<Amount>,
}

impl Thresholds {
    /// These thresholds, or 90% of what the fund was given when it has neither, for the
    /// list of the funds near their limit (docs/specs/acquisitions/fund-in-view.md, item 5).
    #[must_use]
    pub fn or_usual(self) -> Self {
        if self.percent.is_some() || self.amount.is_some() {
            return self;
        }
        Self {
            percent: Some(Percent::NEAR_LIMIT),
            ..self
        }
    }
}

/// The warnings a fund gives when `adding` is ordered on top of its own ordered and
/// spent (item 16); with `adding` zero, the warnings of its list. Each limit is passed
/// only when strictly exceeded. A line that costs more than is available gives that
/// warning alone, as in Koha.
///
/// Koha: `acqui/addorder.pl` (`budget_exceeded`, `encumbrance_exceeded`,
/// `expenditure_exceeded`), which compares the fund's own totals, not its subtree's.
#[must_use]
pub fn warnings(fund: Thresholds, own: Totals, adding: Balance) -> Vec<FundWarning> {
    let used = own.used() + adding;
    let allocated = Balance::from(fund.allocated);
    let available = own.available(fund.allocated);
    if adding > available {
        return vec![FundWarning::OverAvailable { available }];
    }
    let mut passed = Vec::new();
    if let Some(percent) = fund.percent {
        // used > allocated × percent / 100, kept in whole numbers: the percentage is
        // in hundredths, so both sides are scaled by 10,000.
        let limit = allocated
            .millionths()
            .saturating_mul(i128::from(percent.hundredths()));
        if used.millionths().saturating_mul(10_000) > limit {
            passed.push(FundWarning::OverPercent { percent });
        }
    }
    if let Some(amount) = fund.amount
        && used > Balance::from(amount)
    {
        passed.push(FundWarning::OverAmount { amount });
    }
    passed
}

#[cfg(test)]
#[path = "totals_oracle.rs"]
mod oracle;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisitions::amount::AMOUNT_SCALE;

    /// Millionths in one unit.
    const UNIT: i64 = AMOUNT_SCALE;

    fn price(units_and_millionths: i64) -> Price {
        Price {
            tax_included: Some(units_and_millionths),
            tax_excluded: Some(units_and_millionths * 10 / 11),
        }
    }

    fn line(
        fund: i64,
        quantity: i64,
        state: LineState,
        estimated: i64,
        unit: Option<i64>,
    ) -> LineCost {
        LineCost {
            fund: FundId(fund),
            quantity,
            state,
            estimated: price(estimated),
            unit: unit.map_or_else(Price::default, price),
        }
    }

    fn node(id: i64, parent: Option<i64>, units: i64) -> FundNode {
        FundNode {
            id: FundId(id),
            parent: parent.map(FundId),
            allocated: Amount::from_millionths(units * UNIT).unwrap(),
        }
    }

    #[test]
    fn unspent_is_the_amount_less_what_was_spent_and_never_below_nothing() {
        let amount = Amount::from_millionths(100 * UNIT).unwrap();
        let spent = |units: i64| Balance(i128::from(units * UNIT));
        assert_eq!(unspent(amount, spent(30)).millionths(), 70 * UNIT);
        assert_eq!(unspent(amount, spent(100)), Amount::ZERO);
        assert_eq!(unspent(amount, spent(130)), Amount::ZERO);
        // A credit spent below nothing leaves more than the amount, as Koha's sum does.
        assert_eq!(unspent(amount, spent(-5)).millionths(), 105 * UNIT);
        assert_eq!(unspent(Amount::ZERO, spent(0)), Amount::ZERO);
    }

    #[test]
    fn rounding_is_to_the_cent_halves_away_from_zero() {
        let round = |millionths| PriceRounding::NearestCent.round(millionths);
        assert_eq!(round(29_997_000), 30_000_000);
        assert_eq!(round(10_005_000), 10_010_000);
        assert_eq!(round(10_004_999), 10_000_000);
        assert_eq!(round(-10_005_000), -10_010_000);
        assert_eq!(PriceRounding::Exact.round(29_997_000), 29_997_000);
        assert_eq!(Balance(-1_234_565_000).to_string(), "-1234.57");
        assert_eq!(Balance(5_000).to_string(), "0.01");
    }

    #[test]
    fn three_copies_with_a_discount_round_each_copy() {
        // Edge case 8: 3 copies at 33.33 less 10% cost 29.997 each.
        let lines = [line(1, 3, LineState::Ordered, 29_997_000, None)];
        let funds = [node(1, None, 1_000)];
        let exact = fund_totals(&funds, &lines, &[], FundValues::default());
        assert_eq!(exact[&FundId(1)].own.ordered, Balance(89_991_000));
        let rounded = FundValues {
            rounding: PriceRounding::NearestCent,
            ..FundValues::default()
        };
        let cents = fund_totals(&funds, &lines, &[], rounded);
        assert_eq!(cents[&FundId(1)].own.ordered, Balance(90_000_000));
        assert_eq!(cents[&FundId(1)].available, Balance(910_000_000));
    }

    #[test]
    fn lines_count_as_ordered_or_spent_by_their_state() {
        let lines = [
            line(1, 2, LineState::Ordered, 10 * UNIT, Some(99 * UNIT)),
            line(1, 1, LineState::Received, 10 * UNIT, Some(12 * UNIT)),
            line(1, 1, LineState::Received, 7 * UNIT, None),
            line(1, 5, LineState::Cancelled, 10 * UNIT, None),
            LineCost {
                estimated: Price::default(),
                ..line(1, 4, LineState::Ordered, 0, None)
            },
        ];
        let funds = [node(1, None, 100)];
        let totals = &fund_totals(&funds, &lines, &[], FundValues::default())[&FundId(1)];
        assert_eq!(totals.own.ordered, Balance(20 * 1_000_000));
        assert_eq!(totals.own.spent, Balance(19 * 1_000_000));
        assert_eq!(totals.ordered_from, [Source::Line(0)]);
        assert_eq!(totals.spent_from, [Source::Line(1), Source::Line(2)]);
        // Without tax, the other side of each price is summed.
        let without = FundValues {
            include_tax: false,
            ..FundValues::default()
        };
        let totals = &fund_totals(&funds, &lines, &[], without)[&FundId(1)];
        assert_eq!(totals.own.ordered, Balance(2 * 9_090_909));
    }

    #[test]
    fn invoices_charge_shipping_and_adjustments() {
        let adjustment = |fund, amount, encumber_while_open| AdjustmentCost {
            fund: Some(FundId(fund)),
            amount,
            encumber_while_open,
        };
        let invoices = [
            InvoiceCost {
                closed: false,
                shipping: Some((FundId(1), 15 * UNIT)),
                adjustments: vec![
                    adjustment(1, 3 * UNIT, true),
                    adjustment(1, 50 * UNIT, false),
                ],
            },
            InvoiceCost {
                closed: true,
                shipping: None,
                adjustments: vec![
                    adjustment(1, -4 * UNIT, false),
                    AdjustmentCost {
                        fund: None,
                        ..adjustment(1, 9 * UNIT, true)
                    },
                ],
            },
        ];
        let funds = [node(1, None, 100)];
        let totals = &fund_totals(&funds, &[], &invoices, FundValues::default())[&FundId(1)];
        assert_eq!(totals.own.ordered, Balance(3 * 1_000_000));
        assert_eq!(totals.own.spent, Balance(11 * 1_000_000));
        assert_eq!(
            totals.spent_from,
            [
                Source::Shipping(0),
                Source::Adjustment {
                    invoice: 1,
                    adjustment: 0
                }
            ]
        );
    }

    #[test]
    fn one_fund_reads_what_invoices_charge_it_as_the_tree_does() {
        let invoices = [
            InvoiceCost {
                closed: false,
                shipping: Some((FundId(1), 15 * UNIT)),
                adjustments: vec![
                    AdjustmentCost {
                        fund: Some(FundId(1)),
                        amount: 3 * UNIT,
                        encumber_while_open: true,
                    },
                    AdjustmentCost {
                        fund: Some(FundId(2)),
                        amount: 7 * UNIT,
                        encumber_while_open: true,
                    },
                ],
            },
            InvoiceCost {
                closed: true,
                shipping: Some((FundId(2), UNIT)),
                adjustments: vec![AdjustmentCost {
                    fund: Some(FundId(1)),
                    amount: -4 * UNIT,
                    encumber_while_open: false,
                }],
            },
        ];
        let funds = [node(1, None, 100), node(2, None, 100)];
        let tree = fund_totals(&funds, &[], &invoices, FundValues::default());
        for fund in [FundId(1), FundId(2)] {
            assert_eq!(invoice_totals(fund, &invoices), tree[&fund].own);
        }
        assert_eq!(invoice_totals(FundId(3), &invoices), Totals::default());
    }

    #[test]
    fn a_subtree_adds_every_fund_under_it() {
        // 1 > 2 > 3, and 4 beside 1; a cost charged to a fund not listed is left out.
        let funds = [
            node(1, None, 100),
            node(2, Some(1), 50),
            node(3, Some(2), 20),
            node(4, None, 10),
        ];
        let lines = [
            line(1, 1, LineState::Ordered, UNIT, None),
            line(2, 1, LineState::Received, 2 * UNIT, None),
            line(3, 1, LineState::Ordered, 4 * UNIT, None),
            line(4, 1, LineState::Ordered, 8 * UNIT, None),
            line(9, 1, LineState::Ordered, 16 * UNIT, None),
        ];
        let totals = fund_totals(&funds, &lines, &[], FundValues::default());
        let top = &totals[&FundId(1)];
        assert_eq!(top.subtree.ordered, Balance(5 * 1_000_000));
        assert_eq!(top.subtree.spent, Balance(2 * 1_000_000));
        assert_eq!(top.available, Balance(99 * 1_000_000));
        assert_eq!(top.available_subtree, Balance(93 * 1_000_000));
        assert_eq!(totals[&FundId(2)].subtree.used(), Balance(6 * 1_000_000));
        assert_eq!(totals[&FundId(4)].subtree.used(), Balance(8 * 1_000_000));
        // A loop the writer never stores still ends.
        let looped = [node(5, Some(6), 1), node(6, Some(5), 1)];
        assert_eq!(
            fund_totals(&looped, &[], &[], FundValues::default()).len(),
            2
        );
    }

    #[test]
    fn warnings_need_a_limit_strictly_passed() {
        let fund = Thresholds {
            allocated: Amount::from_millionths(100 * UNIT).unwrap(),
            percent: Some(Percent::from_hundredths(9_000).unwrap()),
            amount: Some(Amount::from_millionths(95 * UNIT).unwrap()),
        };
        let own = Totals {
            ordered: Balance(50 * 1_000_000),
            spent: Balance(30 * 1_000_000),
        };
        let units = |units: i128| Balance(units * 1_000_000);
        assert_eq!(warnings(fund, own, units(10)), []);
        assert_eq!(
            warnings(fund, own, units(11)),
            [FundWarning::OverPercent {
                percent: Percent::from_hundredths(9_000).unwrap()
            }]
        );
        assert_eq!(warnings(fund, own, units(16)).len(), 2);
        assert_eq!(
            warnings(fund, own, units(21)),
            [FundWarning::OverAvailable {
                available: units(20)
            }]
        );

        let plain = Thresholds {
            percent: None,
            amount: None,
            ..fund
        };
        assert_eq!(warnings(plain, own, units(20)), []);
    }

    proptest::proptest! {
        /// Each top fund's subtree holds exactly the costs of the funds under it, so
        /// the top funds together hold every cost charged to a listed fund once.
        #[test]
        fn top_subtrees_add_up_to_every_cost(
            parents in proptest::collection::vec(proptest::option::of(0usize..8), 1..9),
            charges in proptest::collection::vec((0usize..9, 1i64..5, -1_000i64..100_000, proptest::bool::ANY), 0..30),
        ) {
            // A fund only goes under an earlier one, as a tree the writer allows.
            let funds: Vec<FundNode> = parents
                .iter()
                .enumerate()
                .map(|(index, parent)| {
                    let parent = parent.filter(|parent| *parent < index);
                    node(i64::try_from(index).unwrap(), parent.map(|parent| i64::try_from(parent).unwrap()), 1)
                })
                .collect();
            let lines: Vec<LineCost> = charges
                .iter()
                .map(|(fund, quantity, price, received)| {
                    let state = if *received { LineState::Received } else { LineState::Ordered };
                    line(i64::try_from(*fund).unwrap(), *quantity, state, *price, None)
                })
                .collect();
            let totals = fund_totals(&funds, &lines, &[], FundValues::default());
            let all: Balance = totals.values().fold(Balance::ZERO, |sum, fund| sum + fund.own.used());
            let tops: Balance = funds
                .iter()
                .filter(|fund| fund.parent.is_none())
                .fold(Balance::ZERO, |sum, fund| sum + totals[&fund.id].subtree.used());
            proptest::prop_assert_eq!(all, tops);
        }
    }
}
