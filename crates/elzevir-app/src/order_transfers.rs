// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving an order line to another vendor's open basket
//! (docs/specs/acquisitions/orders.md, item 20; Koha: `TransferOrder`,
//! `transferorder.pl`). The line is cancelled and a copy with the same record, fund,
//! terms and prices takes its place in the other basket, with its Items and suggestion;
//! both lines record the move (Koha: `aqorders_transfers`).

use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::baskets::BasketId;
use crate::order_lines::LineId;

/// A line to move (item 20).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineTransfer {
    /// The line.
    pub id: LineId,
    /// The version the person read.
    pub row_version: i64,
    /// The open basket it moves to.
    pub basket: BasketId,
    /// Now in the library time zone: the day the line is cancelled and moved on.
    pub at: Zoned,
}

/// What moving a line did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transferred {
    /// The line that moved, now cancelled.
    pub from: LineId,
    /// Its copy in the other basket.
    pub to: LineId,
}

/// One end of a move, as a line's page names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferEnd {
    /// The line at the other end.
    pub line: LineId,
    /// Its basket.
    pub basket: BasketId,
    /// The basket's name.
    pub basket_name: String,
    /// The basket's vendor's name.
    pub vendor_name: String,
    /// The day of the move.
    pub on: Date,
}

/// Where a line came from and went to; both are `None` for a line never moved.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineTransfers {
    /// The line this one was copied from.
    pub from: Option<TransferEnd>,
    /// The copy this line became.
    pub to: Option<TransferEnd>,
}
