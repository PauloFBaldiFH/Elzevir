// SPDX-License-Identifier: GPL-3.0-or-later
//! The page that makes a basket's lines from a staged MARC file
//! (docs/specs/acquisitions/orders.md, item 15).

use askama::Template;

use crate::{FundGroup, I18n, OrderLineItems};

/// `GET /equipe/aquisicao/cestas/{id}/linhas/arquivo`: the operator's staged batches, or
/// the records of one with the lines each makes.
#[derive(Template)]
#[template(path = "staff_order_file.html")]
pub struct StaffOrderFile<'a> {
    /// The language.
    pub t: &'a I18n,
    /// The form token.
    pub csrf: &'a str,
    /// The basket's name.
    pub basket: String,
    /// The basket's page.
    pub basket_page: String,
    /// The page itself.
    pub action: String,
    /// What the last lines made did, after they were made.
    pub made: Option<OrderFileMade>,
    /// The operator's batches, when none is chosen.
    pub batches: Vec<OrderFileBatch>,
    /// The batch chosen, with its records.
    pub chosen: Option<OrderFileChosen>,
}

/// One staged batch the operator may order from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderFileBatch {
    /// Where it leads: its records here when it is ready, else its review.
    pub url: String,
    /// Its name and format.
    pub label: String,
    /// What it needs, empty when it is ready.
    pub detail: String,
}

/// A batch's records, a page at a time.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderFileChosen {
    /// The batch.
    pub id: String,
    /// The revision read.
    pub revision: u64,
    /// Where it is reviewed on the import page.
    pub review: String,
    /// The funds offered for records whose file names none.
    pub funds: Vec<FundGroup>,
    /// How many records the batch has, said.
    pub count: String,
    /// How many of them were ordered already, said, when any were.
    pub ordered: Option<String>,
    /// This page's records.
    pub records: Vec<OrderFileRecord>,
    /// The Items' fields for records whose file gives none, when the basket makes its
    /// Items on ordering.
    pub items: Option<OrderLineItems>,
    /// The previous page, if any.
    pub previous: Option<String>,
    /// The next page, if any.
    pub next: Option<String>,
}

/// One record of a batch and what it makes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderFileRecord {
    /// Its zero-based position, which the form sends.
    pub index: u64,
    /// Its title.
    pub title: String,
    /// What its line is for: the stored record, a new one, or nothing.
    pub target: String,
    /// Each line it makes, said.
    pub lines: Vec<String>,
    /// Why it makes no line, when it makes none.
    pub problem: Option<String>,
}

/// What making the lines did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OrderFileMade {
    /// How many lines were made, said.
    pub summary: String,
    /// Each record left without its lines, and why.
    pub left: Vec<String>,
}
