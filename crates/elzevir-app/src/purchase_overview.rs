// SPDX-License-Identifier: GPL-3.0-or-later
//! What a purchase has to spend and what waits in purchasing
//! (docs/specs/acquisitions/fund-in-view.md): a fund's money before and after the line on
//! the screen, and the funds near their limit, the baskets left open and the uncertain
//! prices of the pending lists.

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::totals::{Balance, FundValues, FundWarning, Totals};
use jiff::civil::Date;

use crate::baskets::BasketId;
use crate::order_lines::{LineId, LineOrder, LinesError};
use crate::staff::StaffId;

/// How many entries a page of a pending list shows (item 9).
pub const PENDINGS_PER_PAGE: usize = 50;

/// The fund a line form has chosen and the line it describes so far (item 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundQuestion {
    /// The basket the line is in.
    pub basket: BasketId,
    /// The stored line being changed and the version read of it; its old cost counts as
    /// free.
    pub edited: Option<(LineId, i64)>,
    /// The fund.
    pub fund: FundId,
    /// The line, when every field of the form can be read.
    pub order: Option<LineOrder>,
    /// How the library sums its funds.
    pub values: FundValues,
}

/// A fund's money, before and after a line (items 1 to 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundInView {
    /// What it was given.
    pub allocated: Amount,
    /// What it has ordered and spent, without the line.
    pub own: Totals,
    /// What the line costs it; `None` while the form cannot be priced.
    pub line: Option<Balance>,
    /// The warnings that saving the line would show.
    pub warnings: Vec<FundWarning>,
}

impl FundInView {
    /// What is available before the line.
    #[must_use]
    pub fn available(&self) -> Balance {
        self.own.available(self.allocated)
    }

    /// What is left after the line; below zero when the line costs more than there is.
    #[must_use]
    pub fn left(&self) -> Option<Balance> {
        Some(self.available() - self.line?)
    }
}

/// A fund of an active budget that is near its limit or past it (item 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FundNearLimit {
    /// The fund.
    pub fund: FundId,
    /// Its code.
    pub code: String,
    /// Its name.
    pub name: String,
    /// Its budget.
    pub budget: BudgetId,
    /// The budget's description.
    pub budget_name: String,
    /// What the fund was given.
    pub allocated: Amount,
    /// What it has ordered and spent.
    pub own: Totals,
    /// The limits it passed.
    pub warnings: Vec<FundWarning>,
}

/// A basket still open after the days asked (item 6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BasketLeftOpen {
    /// The basket.
    pub basket: BasketId,
    /// Its name.
    pub name: String,
    /// Its vendor's name.
    pub vendor: String,
    /// The day it was created.
    pub created_on: Date,
    /// How many of its lines are not cancelled.
    pub lines: u32,
}

/// A line whose price is still uncertain (item 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UncertainPrice {
    /// The line.
    pub line: LineId,
    /// The title of the record it buys; `None` when the record was deleted.
    pub title: Option<String>,
    /// Its basket.
    pub basket: BasketId,
    /// The basket's name.
    pub basket_name: String,
    /// The basket's vendor.
    pub vendor: String,
    /// The code of its fund.
    pub fund: String,
    /// The copies it orders.
    pub quantity: u32,
    /// Its estimated cost, in the library's currency.
    pub estimated: Amount,
}

/// One page of a pending list, with the size of the whole list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPage<T> {
    /// The entries of the page.
    pub entries: Vec<T>,
    /// How many entries the list has.
    pub total: u32,
}

/// The money and the pending lists of purchasing.
pub trait PurchaseOverview: Send + Sync {
    /// The fund `question` names, before and after its line, as `staff` may use it.
    ///
    /// # Errors
    /// [`LinesError::Refused`] when the basket, the line or the fund is not one `staff` may
    /// use or the line cannot be priced; [`LinesError::Unavailable`] when storage fails.
    fn fund_in_view(
        &self,
        staff: StaffId,
        question: &FundQuestion,
    ) -> Result<FundInView, LinesError>;

    /// Every fund of an active budget near its limit or past it, by budget and code.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn funds_near_limit(&self, values: FundValues) -> Result<Vec<FundNearLimit>, LinesError>;

    /// The open baskets created before `day`, oldest first, from page `page`, the first
    /// being zero. Standing baskets stay open on purpose and are left out.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn baskets_left_open(
        &self,
        day: Date,
        page: usize,
    ) -> Result<PendingPage<BasketLeftOpen>, LinesError>;

    /// The lines neither cancelled nor complete whose price is uncertain, oldest first, from page `page`.
    ///
    /// # Errors
    /// [`LinesError::Unavailable`] when storage fails.
    fn uncertain_prices(&self, page: usize) -> Result<PendingPage<UncertainPrice>, LinesError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_is_what_there_was_less_the_line() {
        let cents = |cents: i64| Amount::from_millionths(cents * 10_000).unwrap();
        let mut view = FundInView {
            allocated: cents(100_000),
            own: Totals {
                ordered: Balance::from(cents(30_000)),
                spent: Balance::from(cents(20_000)),
            },
            line: None,
            warnings: Vec::new(),
        };
        assert_eq!(view.available().cents(), 50_000);
        assert_eq!(view.left(), None);
        view.line = Some(Balance::from(cents(60_050)));
        assert_eq!(view.left().unwrap().cents(), -10_050);
    }
}
