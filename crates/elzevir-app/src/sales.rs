// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library sells at the desk, each sale, and the money given back of one
//! (docs/specs/circulation/sales.md).
//!
//! Koha: `Koha/Charges/Sales.pm`, `pos/pay.pl` and `pos/register.pl`.

use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::accounts::{AccountLineId, SendId};
use crate::cash::{CashRegisterId, NoCashSession};
use crate::patron_payment_methods::PaymentMethodId;
use crate::staff::{Permission, StaffId};

/// The most articles a library keeps, archived ones too.
pub const MAX_ARTICLES: usize = 500;
/// Most characters of the name of an article.
pub const MAX_ARTICLE_NAME: usize = 100;
/// The highest price of an article, in cents.
pub const MAX_PRICE: Money = Money(99_999_999);
/// The most articles in one sale.
pub const MAX_LINES: usize = 50;
/// The most times an article is in one sale.
pub const MAX_QUANTITY: u32 = 999;
/// Most characters of the reason of a refund.
pub const MAX_REASON: usize = 500;
/// Sales on one page of the list.
pub const SALES_PAGE_SIZE: usize = 50;

/// An article.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ArticleId(pub i64);

/// A sale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SaleId(pub i64);

/// What the library says of an article (item 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArticleDetails {
    /// Its name, one among the articles in use.
    pub name: String,
    /// Its price; zero asks it at each sale.
    pub price: Money,
    /// The branches that sell it; none chosen is all of them.
    pub branches: Vec<BranchId>,
}

impl ArticleDetails {
    /// The details as stored: the name trimmed, each branch once.
    ///
    /// # Errors
    ///
    /// The name or the price is not taken.
    pub fn checked(&self) -> Result<Self, SalesRefusal> {
        let name = self.name.trim();
        let length = name.chars().count();
        if length == 0 || length > MAX_ARTICLE_NAME || name.chars().any(char::is_control) {
            return Err(SalesRefusal::BadName);
        }
        if self.price.0 < 0 || self.price > MAX_PRICE {
            return Err(SalesRefusal::BadPrice);
        }
        let mut branches = self.branches.clone();
        branches.sort_unstable();
        branches.dedup();
        Ok(Self {
            name: name.to_owned(),
            price: self.price,
            branches,
        })
    }
}

/// A change of an article.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArticleChange {
    /// What is said of it.
    Details(ArticleDetails),
    /// Takes it out of use, or brings it back.
    Archived(bool),
}

/// An article in a sale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaleItem {
    /// The article.
    pub article: ArticleId,
    /// How many.
    pub quantity: u32,
    /// What each costs in this sale.
    pub unit: Money,
    /// The price of the article that the person was shown (item 7).
    pub shown: Money,
}

/// A sale being made (items 5 to 11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sell {
    /// The branch of the desk.
    pub desk: BranchId,
    /// The register the money enters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<CashRegisterId>,
    /// How it is paid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<PaymentMethodId>,
    /// Who buys, when the library knows them and was told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patron: Option<PatronId>,
    /// What is sold.
    pub items: Vec<SaleItem>,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The form this came from.
    pub send: SendId,
}

/// Money given back of one article of a sale (items 16 to 18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GiveBack {
    /// The branch of the desk.
    pub desk: BranchId,
    /// The register the money leaves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<CashRegisterId>,
    /// How it is given back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<PaymentMethodId>,
    /// The sale.
    pub sale: SaleId,
    /// The charge of the article.
    pub line: AccountLineId,
    /// How much.
    pub amount: Money,
    /// Why.
    pub reason: String,
    /// When, in the library's time zone.
    pub at: Zoned,
    /// The form this came from.
    pub send: SendId,
}

/// A change of the articles, or a sale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SalesCommand {
    /// Adds an article.
    AddArticle(ArticleDetails),
    /// Changes one.
    ChangeArticle {
        /// The article.
        article: ArticleId,
        /// The version the change was made over.
        row_version: i64,
        /// What changes.
        change: ArticleChange,
    },
    /// Sells.
    Sell(Sell),
    /// Gives money back.
    Refund(GiveBack),
}

impl SalesCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::AddArticle(_) => "sales.add_article",
            Self::ChangeArticle { .. } => "sales.change_article",
            Self::Sell(_) => "sales.sell",
            Self::Refund(_) => "sales.refund",
        }
    }

    /// The branch of the desk; the articles are of the whole library.
    #[must_use]
    pub const fn branch(&self) -> Option<BranchId> {
        match self {
            Self::AddArticle(_) | Self::ChangeArticle { .. } => None,
            Self::Sell(sold) => Some(sold.desk),
            Self::Refund(back) => Some(back.desk),
        }
    }

    /// The permission it needs (items 4, 5 and 17).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::AddArticle(_) | Self::ChangeArticle { .. } => Permission::SaleArticles,
            Self::Sell(_) => Permission::CashSessions,
            Self::Refund(_) => Permission::RefundSales,
        }
    }

    /// The command as stored: its texts trimmed, its amounts and quantities checked.
    ///
    /// # Errors
    ///
    /// Why it is not taken.
    pub fn checked(&self) -> Result<Self, SalesRefusal> {
        let mut checked = self.clone();
        match &mut checked {
            Self::AddArticle(details)
            | Self::ChangeArticle {
                change: ArticleChange::Details(details),
                ..
            } => *details = details.checked()?,
            Self::ChangeArticle { .. } => {}
            Self::Sell(sold) => {
                sold.total()?;
            }
            Self::Refund(back) => {
                let reason = back.reason.trim();
                if reason.is_empty() || reason.chars().count() > MAX_REASON {
                    return Err(SalesRefusal::Reason);
                }
                if back.amount.0 <= 0 {
                    return Err(SalesRefusal::NotPositive);
                }
                back.reason = reason.to_owned();
            }
        }
        Ok(checked)
    }
}

impl SaleItem {
    /// What these cost: whole cents, times how many (item 6).
    ///
    /// Koha: `Koha::Charges::Sales::purchase`, in floating point.
    ///
    /// # Errors
    ///
    /// None of it is sold, too many are, or the price is not one.
    pub fn cost(&self) -> Result<Money, SalesRefusal> {
        if self.quantity == 0 || self.quantity > MAX_QUANTITY {
            return Err(SalesRefusal::Quantity);
        }
        if self.unit.0 <= 0 {
            return Err(SalesRefusal::NoPrice(self.article));
        }
        if self.unit > MAX_PRICE {
            return Err(SalesRefusal::BadPrice);
        }
        self.unit
            .0
            .checked_mul(i64::from(self.quantity))
            .map(Money)
            .ok_or(SalesRefusal::BadPrice)
    }
}

impl Sell {
    /// What the sale costs.
    ///
    /// # Errors
    ///
    /// Nothing is sold, too much is, or one of its articles may not be sold so.
    pub fn total(&self) -> Result<Money, SalesRefusal> {
        if self.items.is_empty() {
            return Err(SalesRefusal::NothingSold);
        }
        if self.items.len() > MAX_LINES {
            return Err(SalesRefusal::TooManyLines);
        }
        self.items.iter().try_fold(Money(0), |total, item| {
            (total.0.checked_add(item.cost()?.0))
                .map(Money)
                .ok_or(SalesRefusal::BadPrice)
        })
    }
}

/// What a command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SalesOutput {
    /// The article added or changed.
    Article(ArticleId),
    /// The sale made, or the one the same form made before.
    Sold {
        /// The sale.
        sale: SaleId,
        /// The same form had been sent already.
        again: bool,
    },
    /// Money was given back of the sale.
    Refunded(SaleId),
}

/// Why a command did not happen. Nothing was written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SalesRefusal {
    /// The name is missing or too long.
    #[error("an article needs a name of 1 to {MAX_ARTICLE_NAME} characters")]
    BadName,
    /// Another article in use has the name.
    #[error("another article has this name")]
    NameTaken,
    /// The price is not between zero and the highest.
    #[error("the price is not one of an article")]
    BadPrice,
    /// The library keeps as many articles as it may.
    #[error("the library has {MAX_ARTICLES} articles already")]
    TooManyArticles,
    /// No article has this number.
    #[error("no such article")]
    UnknownArticle,
    /// No branch has this number.
    #[error("no such branch")]
    UnknownBranch,
    /// Somebody changed the article since it was read.
    #[error("the article was changed meanwhile")]
    Stale,
    /// Nothing was chosen.
    #[error("nothing is sold")]
    NothingSold,
    /// Too many articles in one sale.
    #[error("a sale has at most {MAX_LINES} articles")]
    TooManyLines,
    /// None, or too many, of an article.
    #[error("an article is sold 1 to {MAX_QUANTITY} times")]
    Quantity,
    /// The price of an article was not said.
    #[error("the price of article {} was not said", .0.0)]
    NoPrice(ArticleId),
    /// The article is archived, or the branch does not sell it.
    #[error("the branch does not sell `{0}`")]
    NotSoldHere(String),
    /// The price changed since the page was read (item 7).
    #[error("`{name}` now costs {}", price.0)]
    PriceChanged {
        /// The article.
        name: String,
        /// Its price now.
        price: Money,
    },
    /// No payment method has this number.
    #[error("no such payment method")]
    UnknownMethod,
    /// The library asks for the method of each payment.
    #[error("the payment method is missing")]
    MethodMissing,
    /// The money finds no session of a cash register.
    #[error(transparent)]
    Cash(#[from] NoCashSession),
    /// No patron has this number.
    #[error("no such patron")]
    UnknownPatron,
    /// No sale of the branch has this number, or the sale has no such article.
    #[error("no such sale")]
    UnknownSale,
    /// Nothing, or less than nothing.
    #[error("the amount must be more than zero")]
    NotPositive,
    /// More than what was paid and not given back yet.
    #[error("at most {} may be given back", most.0)]
    MoreThanPaid {
        /// What may still be given back.
        most: Money,
    },
    /// The reason is missing or too long.
    #[error("a reason of 1 to {MAX_REASON} characters is needed")]
    Reason,
}

/// An article as the library keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    /// The article.
    pub id: ArticleId,
    /// Its version.
    pub row_version: i64,
    /// What the library says of it.
    pub details: ArticleDetails,
    /// The names of the branches that sell it; empty is all of them.
    pub branch_names: Vec<String>,
    /// Out of use.
    pub archived: bool,
}

impl Article {
    /// Whether `branch` sells it.
    #[must_use]
    pub fn sold_at(&self, branch: BranchId) -> bool {
        !self.archived
            && (self.details.branches.is_empty() || self.details.branches.contains(&branch))
    }
}

/// An article of a sale that was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoldItem {
    /// Its charge.
    pub line: AccountLineId,
    /// Its name that day.
    pub name: String,
    /// How many.
    pub quantity: u32,
    /// What each cost.
    pub unit: Money,
    /// What they cost together.
    pub amount: Money,
    /// What was given back of it.
    pub refunded: Money,
}

impl SoldItem {
    /// What may still be given back (item 16).
    #[must_use]
    pub const fn refundable(&self) -> Money {
        Money(self.amount.0 - self.refunded.0)
    }
}

/// A sale that was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sale {
    /// The sale.
    pub id: SaleId,
    /// Its branch.
    pub branch: BranchId,
    /// The name of the branch.
    pub branch_name: String,
    /// When, as stored: with the library's time zone.
    pub at: String,
    /// Who sold, when a staff account did.
    pub seller: Option<String>,
    /// Who bought, when the library was told.
    pub patron: Option<PatronId>,
    /// How it was paid.
    pub method: Option<String>,
    /// The number of its receipt, when the library numbers them.
    pub receipt: Option<String>,
    /// What was sold.
    pub items: Vec<SoldItem>,
}

impl Sale {
    /// What was paid.
    #[must_use]
    pub fn total(&self) -> Money {
        Money(self.items.iter().map(|item| item.amount.0).sum())
    }

    /// What was given back.
    #[must_use]
    pub fn refunded(&self) -> Money {
        Money(self.items.iter().map(|item| item.refunded.0).sum())
    }
}

/// A sale on the list (item 15).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleRow {
    /// The sale.
    pub id: SaleId,
    /// When, as stored.
    pub at: String,
    /// Who sold.
    pub seller: Option<String>,
    /// How many articles it has.
    pub articles: usize,
    /// What was paid.
    pub total: Money,
    /// What was given back.
    pub refunded: Money,
}

/// A page of the list of sales.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SalesPage {
    /// The sales, the latest first.
    pub rows: Vec<SaleRow>,
    /// How many there are.
    pub total: usize,
}

/// The sales could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SalesError {
    /// It was refused.
    #[error(transparent)]
    Refused(#[from] SalesRefusal),
    /// The account may not do it.
    #[error("not permitted")]
    Denied,
    /// The writer queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("sales unavailable: {0}")]
    Unavailable(String),
}

/// Port: the articles and the sales. The store implements it.
pub trait SalesDesk: Send + Sync {
    /// The articles by name, archived ones too.
    ///
    /// # Errors
    ///
    /// [`SalesError::Unavailable`] when storage fails.
    fn articles(&self) -> Result<Vec<Article>, SalesError>;

    /// A sale; `None` when there is none with this number.
    ///
    /// # Errors
    ///
    /// [`SalesError::Unavailable`] when storage fails.
    fn sale(&self, sale: SaleId) -> Result<Option<Sale>, SalesError>;

    /// The sales of `branch`, those of `day` when one is given, the latest first, from the one
    /// at `offset`, at most [`SALES_PAGE_SIZE`].
    ///
    /// # Errors
    ///
    /// [`SalesError::Unavailable`] when storage fails.
    fn sales(
        &self,
        branch: BranchId,
        day: Option<Date>,
        offset: usize,
    ) -> Result<SalesPage, SalesError>;

    /// Applies `command` for the staff account `actor`. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn change_sales(
        &self,
        actor: StaffId,
        command: SalesCommand,
    ) -> Result<SalesOutput, SalesError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(quantity: u32, unit: i64) -> SaleItem {
        SaleItem {
            article: ArticleId(1),
            quantity,
            unit: Money(unit),
            shown: Money(unit),
        }
    }

    fn sell(items: Vec<SaleItem>) -> Sell {
        Sell {
            desk: BranchId(1),
            register: None,
            method: None,
            patron: None,
            items,
            at: "2026-12-31T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            send: SendId::parse(&"a".repeat(64)).unwrap(),
        }
    }

    #[test]
    fn a_sale_is_a_sum_of_whole_cents() {
        // 0.07 three times, and 1.10 three times, which floating point makes 3.3000000000000003.
        assert_eq!(sell(vec![item(3, 7), item(3, 110)]).total(), Ok(Money(351)));
        for (items, why) in [
            (vec![], SalesRefusal::NothingSold),
            (vec![item(1, 1); 51], SalesRefusal::TooManyLines),
            (vec![item(0, 1)], SalesRefusal::Quantity),
            (vec![item(1000, 1)], SalesRefusal::Quantity),
            (vec![item(1, 0)], SalesRefusal::NoPrice(ArticleId(1))),
            (vec![item(1, -1)], SalesRefusal::NoPrice(ArticleId(1))),
            (vec![item(1, MAX_PRICE.0 + 1)], SalesRefusal::BadPrice),
        ] {
            assert_eq!(sell(items).total(), Err(why));
        }
    }

    #[test]
    fn an_article_has_a_name_and_a_price_that_may_be_asked_at_the_sale() {
        let details = |name: &str, price| ArticleDetails {
            name: name.to_owned(),
            price: Money(price),
            branches: vec![BranchId(2), BranchId(1), BranchId(2)],
        };
        let kept = details(" Bag ", 0).checked().unwrap();
        assert_eq!(kept.name, "Bag");
        assert_eq!(kept.branches, [BranchId(1), BranchId(2)]);
        for name in ["", "  ", "a\nb", &"é".repeat(101)] {
            assert_eq!(details(name, 1).checked(), Err(SalesRefusal::BadName));
        }
        for price in [-1, MAX_PRICE.0 + 1] {
            assert_eq!(details("Bag", price).checked(), Err(SalesRefusal::BadPrice));
        }
    }
}
