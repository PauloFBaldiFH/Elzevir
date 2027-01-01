// SPDX-License-Identifier: GPL-3.0-or-later
//! Selling at the desk, each sale, and the articles the library sells
//! (docs/specs/circulation/sales.md, items 4 to 18).

use askama::Template;

use crate::{BarBranch, CashChoice, I18n, Notice};

/// An article the branch sells, on the page that sells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SellRow {
    /// The article.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Its price in cents, as shown.
    pub shown: i64,
    /// What the field of the price holds; empty when it is asked.
    pub price: String,
    /// What the field of how many holds.
    pub quantity: String,
}

/// What was worked out of a sale before it is made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleSum {
    /// The total.
    pub total: String,
    /// What to give back of the money handed, or that it is not enough.
    pub change: Option<String>,
}

/// The page that sells (item 5).
#[derive(Template)]
#[template(path = "staff_sell.html")]
pub struct SellPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's anti-forgery token.
    pub csrf: &'a str,
    /// The form's own number, so that it sells once.
    pub send: String,
    /// What was refused, or done.
    pub notice: Option<Notice>,
    /// The branches where the account works.
    pub branches: Vec<BarBranch>,
    /// The branch that sells.
    pub branch: i64,
    /// How many articles it sells.
    pub total: String,
    /// What it sells.
    pub rows: Vec<SellRow>,
    /// The payment methods, and whether each was chosen.
    pub methods: Vec<(i64, String, bool)>,
    /// Where the money goes.
    pub cash: CashChoice,
    /// The card typed; `None` for who does not work with patrons.
    pub card: Option<String>,
    /// The money handed, as typed.
    pub handed: String,
    /// What was worked out.
    pub sum: Option<SaleSum>,
    /// Whether something typed was not sold.
    pub warns: bool,
    /// Whether the account keeps the articles.
    pub keeps: bool,
}

/// A sale on the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaleListRow {
    /// Its page.
    pub href: String,
    /// Its number.
    pub number: i64,
    /// When.
    pub when: String,
    /// Who sold.
    pub seller: String,
    /// How many articles.
    pub articles: usize,
    /// What was paid.
    pub total: String,
    /// What was given back, when something was.
    pub refunded: Option<String>,
}

/// The sales of a branch (item 15).
#[derive(Template)]
#[template(path = "staff_sales.html")]
pub struct SalesListPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The branches where the account works.
    pub branches: Vec<BarBranch>,
    /// The day asked for, as the field takes it.
    pub day: String,
    /// How many sales there are.
    pub total: String,
    /// The sales.
    pub rows: Vec<SaleListRow>,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// An article of a sale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoldRow {
    /// Its charge.
    pub line: i64,
    /// Its name that day.
    pub name: String,
    /// How many.
    pub quantity: u32,
    /// What each cost.
    pub unit: String,
    /// What they cost.
    pub amount: String,
    /// What was given back of it, when something was.
    pub refunded: Option<String>,
    /// What may still be given back, when something may.
    pub refundable: Option<String>,
}

/// What was typed to give money back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RefundTyped {
    /// The charge chosen.
    pub line: Option<i64>,
    /// How much.
    pub amount: String,
    /// Why.
    pub reason: String,
}

/// A sale, which is also its receipt (items 13 and 16).
#[derive(Template)]
#[template(path = "staff_sale.html")]
pub struct SalePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's anti-forgery token.
    pub csrf: &'a str,
    /// The form's own number, so that it gives back once.
    pub send: String,
    /// Its address.
    pub url: String,
    /// "Sale 12".
    pub title: String,
    /// What was done or refused.
    pub notice: Option<Notice>,
    /// The branch.
    pub branch: String,
    /// The number of the receipt, when the library numbers them.
    pub receipt: Option<String>,
    /// When.
    pub when: String,
    /// Who sold.
    pub seller: String,
    /// How it was paid.
    pub method: Option<String>,
    /// What was sold.
    pub rows: Vec<SoldRow>,
    /// What was paid.
    pub total: String,
    /// What was given back, when something was.
    pub refunded: Option<String>,
    /// The record of who bought, for who works with patrons.
    pub buyer: Option<String>,
    /// Whether the receipt goes to the printer by itself.
    pub prints: bool,
    /// Whether money may be given back here.
    pub gives_back: bool,
    /// The payment methods, and whether each was chosen.
    pub methods: Vec<(i64, String, bool)>,
    /// Where the money leaves.
    pub cash: CashChoice,
    /// What was typed.
    pub typed: RefundTyped,
    /// Whether what was typed was refused.
    pub warns: bool,
}

/// An article on the list the library keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArticleRow {
    /// Its page.
    pub href: String,
    /// Its name.
    pub name: String,
    /// Its price, or that it is asked.
    pub price: String,
    /// The branches that sell it.
    pub branches: String,
    /// Out of use.
    pub archived: bool,
}

/// The articles the library sells (item 4).
#[derive(Template)]
#[template(path = "staff_articles.html")]
pub struct ArticlesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was just done.
    pub notice: Option<Notice>,
    /// How many there are.
    pub total: String,
    /// The articles.
    pub rows: Vec<ArticleRow>,
}

/// An article, to add or to change.
#[derive(Template)]
#[template(path = "staff_article.html")]
pub struct ArticlePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The session's anti-forgery token.
    pub csrf: &'a str,
    /// Its name, or "New article".
    pub heading: String,
    /// Where the form goes.
    pub action: String,
    /// The version it changes; `None` adds one.
    pub row_version: Option<i64>,
    /// What was refused or done.
    pub notice: Option<Notice>,
    /// The name.
    pub name: String,
    /// The price; empty asks it at the sale.
    pub price: String,
    /// The branches, and whether each was chosen.
    pub branches: Vec<BarBranch>,
    /// Out of use.
    pub archived: bool,
    /// Whether what was typed was refused.
    pub warns: bool,
}
