// SPDX-License-Identifier: GPL-3.0-or-later
//! What an order line is related to, as its page draws it
//! (docs/specs/interface/relation-map.md, items 15 to 19). Every relation is one row that
//! names the other; nothing here is stored a second time.

use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::late_order::LineWait;
use jiff::civil::Date;

use crate::cords::ItemName;
use crate::invoices::InvoiceId;
use crate::order_lines::LineId;
use crate::purchase_suggestions::SuggestionId;

/// What a line was received on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceivedOn {
    /// The invoice.
    pub invoice: InvoiceId,
    /// Its number.
    pub number: String,
    /// The day.
    pub on: Date,
}

/// A line split from another when a part of its copies came
/// (docs/specs/acquisitions/receiving.md, item 14).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinePart {
    /// The line.
    pub line: LineId,
    /// How many copies came.
    pub received: u32,
    /// What they came on.
    pub on: Option<ReceivedOn>,
}

/// What a line is related to, besides its basket, fund, record and subscription, which the
/// line itself names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineRelations {
    /// What tells whether it is late.
    pub wait: LineWait,
    /// The name of its basket's vendor.
    pub vendor: String,
    /// The budget of its fund.
    pub budget: BudgetId,
    /// The suggestion it orders, and the title suggested; never who suggested it.
    pub suggestion: Option<(SuggestionId, String)>,
    /// The line it was split from.
    pub parent: Option<LineId>,
    /// What its own copies came on.
    pub received: Option<ReceivedOn>,
    /// The lines split from it, the newest first, at most as many as asked.
    pub parts: Vec<LinePart>,
    /// How many there are.
    pub part_count: usize,
    /// Its Items, as they were made, at most as many as asked.
    pub items: Vec<ItemName>,
}
